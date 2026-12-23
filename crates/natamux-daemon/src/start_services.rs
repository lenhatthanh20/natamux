//! The workspace service, the GitHub services and the idle pause of the daemon, wired to the
//! terminals and agents.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use natamux_agents::hooks::Signal;
use natamux_git::gh::default_run_gh;
use natamux_proto::tasks::task::Task;
use natamux_pty::Env;
use natamux_store::task_index::TaskIndex;
use serde_json::{Value, json};

use super::{Cells, TaskStore};
use crate::agents::agent_gone::{AgentGone, AgentGoneOptions};
use crate::agents::failure_cause::{ResetOf, reset_in};
use crate::agents::generic_signals::GenericSignals;
use crate::agents::hook_service::{HookOptions, HookService};
use crate::agents::idle_pause::{IdlePause, IdlePauseOptions, PausableShells};
use crate::agents::notice_shells::MainShells;
use crate::agents::notices::{NoticeOptions, NoticeQueue, Stalls};
use crate::agents::questions::{Questions, QuestionsOptions};
use crate::agents::runner::AgentRunner;
use crate::agents::usage_service::{UsageOptions, UsageService};
use crate::config::{Config, home_of};
use crate::github::issue_importer::{IssueImporter, IssueImporterOptions};
use crate::github::issue_linker::{IssueLinker, IssueLinkerOptions, LinkError};
use crate::github::pull_request_watcher::{PullRequestWatcher, PullRequestWatcherOptions};
use crate::projects::repo_trust_worktree::TrustedOf;
use crate::projects::repos::{RepoOptions, Repos, TaskRef};
use crate::shared::event_bus::EventBus;
use crate::shared::jobs::{Jobs, system_clock};
use crate::shared::scheduler::Scheduler;
use crate::stages::runner::StageRunner;
use crate::tasks::errors::TaskError;
use crate::tasks::service::{TaskService, TaskServiceOptions, is_task_ended};
use crate::tasks::store::Store;
use crate::terminals::isolation::Isolation;
use crate::terminals::limits::MAIN_TERMINAL;
use crate::terminals::open_shells::OpenShells;
use crate::terminals::service::TerminalService;
use crate::terminals::types::DEFAULT_SIZE;
use crate::workspaces::agent_once::run_agent_once_with;
use crate::workspaces::branch_sync::sync_branch;
use crate::workspaces::errors::WorkspaceError;
use crate::workspaces::service::{WorkspaceOptions, WorkspaceService};
use crate::workspaces::setup_script::{SETUP_SKIPPED, WORKSPACE_WARNING_EVENT, setup_command};

/// The issue importer, the issue linker (listening) and the pull request watcher (running).
pub(super) fn github_services(
    store: &TaskStore,
    config: &Config,
    scheduler: &Arc<Scheduler>,
) -> (
    Arc<IssueImporter>,
    Arc<IssueLinker>,
    Arc<PullRequestWatcher>,
) {
    let (importer_paths, linker_paths, watcher_paths) = (
        Arc::clone(&store.repos),
        Arc::clone(&store.repos),
        Arc::clone(&store.repos),
    );
    let settings = Arc::clone(&store.repos);
    let issues = Arc::new(IssueImporter::new(IssueImporterOptions {
        tasks: store.tasks.clone(),
        repo_path: Arc::new(move |repo| importer_paths.path_of(repo)),
        gh: default_run_gh(),
        jobs: Arc::clone(&store.jobs),
    }));
    let linker = Arc::new(IssueLinker::new(IssueLinkerOptions {
        tasks: store.tasks.clone(),
        bus: Arc::clone(&store.bus),
        data_dir: config.data_dir.clone(),
        repo_path: Arc::new(move |repo| linker_paths.path_of(repo)),
        settings_of: Arc::new(move |repo| settings.settings_of(repo)),
        gh: default_run_gh(),
        jobs: Arc::clone(&store.jobs),
    }));
    linker.start();
    let data_dir = config.data_dir.to_string_lossy().into_owned();
    let mut watching = PullRequestWatcherOptions::new(
        store.tasks.clone(),
        // A task of a removed project still has its pull request: gh runs in the data folder.
        Arc::new(move |repo| {
            watcher_paths
                .path_of(repo)
                .unwrap_or_else(|_| data_dir.clone())
        }),
        default_run_gh(),
        Arc::clone(scheduler),
    );
    watching.bus = Some(Arc::clone(&store.bus));
    let (syncing, repo_dirs) = (store.tasks.clone(), Arc::clone(&store.repos));
    watching.sync_branch = Arc::new(move |task_id: &str| {
        sync_branch(&syncing, &|repo| repo_dirs.path_of(repo), task_id)
    });
    let pull_requests = Arc::new(PullRequestWatcher::new(watching));
    // The Rust daemon has no login-PATH gate before phase 5, so it starts at once.
    pull_requests.start();
    (issues, linker, pull_requests)
}

/// How long the agent of a subtask waits for the setup script before the owner is asked.
const SETUP_SLOW_MS: u64 = 15 * 60_000;

/// The workspace service, which ends and types into the terminals and asks the agents for their
/// programs.
pub(super) fn workspace_service(
    config: &Config,
    store: &TaskStore,
    scheduler: &Arc<Scheduler>,
    terminals: &TerminalService,
    agents: &Arc<AgentRunner>,
    linker: &Arc<IssueLinker>,
    stages: &StageRunner,
) -> Arc<WorkspaceService> {
    let mut options = WorkspaceOptions::new(
        config.data_dir.clone(),
        config.worktrees_dir.clone(),
        store.tasks.clone(),
        Arc::clone(&store.repos),
        Arc::clone(&store.bus),
        Arc::clone(&store.jobs),
        Arc::clone(scheduler),
    );
    let closing = terminals.clone();
    options.close_terminals = Arc::new(move |task_id: &str| closing.close_and_wait(task_id).wait());
    let typing = terminals.clone();
    let (trust, logging) = (Arc::clone(&store.repos), store.tasks.clone());
    let (holding, trusted) = (stages.clone(), Arc::clone(&store.repos));
    let timers = Arc::clone(scheduler);
    options.before_created = Some(Arc::new(move |task: &Task, worktree: &Path| {
        let has_script = setup_command(worktree, &task.id, cfg!(windows)).is_some();
        if has_script && trusted.is_trusted_in(task.repo.as_deref(), worktree) {
            holding.run.setup_starts(task);
            let (slow, task_id) = (holding.clone(), task.id.clone());
            timers.after(SETUP_SLOW_MS, move || slow.run.setup_slow(&task_id));
        }
    }));
    let running = stages.clone();
    options.on_created = Some(Arc::new(move |task: &Task| {
        if !run_setup(task, &typing, &trust, &logging) {
            running.run.setup_ended(&task.id, None);
        }
    }));
    let programs = Arc::clone(agents);
    options.program_of = Arc::new(move |agent: &str| programs.program_of(agent));
    options.is_installed = Arc::new(natamux_core::login_path::is_on_path);
    let linking = Arc::clone(linker);
    options.pull_request_body =
        Arc::new(move |task: &Task| linking.pull_request_body(task).map_err(link_failure));
    options.run_agent_once = run_agent_once_with(agents.isolation());
    options.trust_paths = Some(agents.trust_paths().clone());
    options.index_in_background = true;
    let service = WorkspaceService::new(options);
    service.empty_trash();
    service
}

/// Types the setup script of a new worktree into its first terminal, and says whether it did. A
/// project whose commands are not approved gets a line in the task's log instead.
fn run_setup(task: &Task, terminals: &TerminalService, repos: &Repos, tasks: &TaskService) -> bool {
    let Some(workspace) = task.workspace.as_deref().map(Path::new) else {
        return false;
    };
    let Some(command) = setup_command(workspace, &task.id, cfg!(windows)) else {
        return false;
    };
    if !repos.is_trusted_in(task.repo.as_deref(), workspace) {
        let payload = json!({ "message": SETUP_SKIPPED });
        let logged = tasks.record_event(&task.id, WORKSPACE_WARNING_EVENT, payload, "system");
        if let Err(error) = logged {
            let id = &task.id;
            eprintln!("The skipped setup script of {id} is not logged: {error}");
        }
        return false;
    }
    // A failed setup run is not a failed workspace.
    terminals
        .run(&task.id, &command, MAIN_TERMINAL, DEFAULT_SIZE)
        .is_ok()
}

/// Whether a project is approved as the folder (a task's worktree) is now, asked at each use.
pub(super) fn trusted_of(repos: &Arc<Repos>) -> TrustedOf {
    let repos = Arc::clone(repos);
    Arc::new(move |repo: Option<&str>, folder: Option<&Path>| {
        repos.is_trusted_in_task(repo, folder)
    })
}

/// An issue that could not be opened for a pull request: 409 as Node, or the task's own error.
fn link_failure(error: LinkError) -> WorkspaceError {
    match error {
        LinkError::Task(error) => WorkspaceError::Task(error),
        LinkError::GitHub(error) => WorkspaceError::GitHub(error.message),
        LinkError::Link(error) => WorkspaceError::Conflict(error.to_string()),
    }
}

impl PausableShells for TerminalService {
    fn watched(&self, task_id: &str, terminal: &str) -> bool {
        TerminalService::watched(self, task_id, terminal)
    }

    fn pause_one(&self, task_id: &str, terminal: &str, minutes: u64) -> bool {
        TerminalService::pause_one(self, task_id, terminal, minutes)
    }
}

/// The idle pause, which ends the shell of an idle agent that no one looks at.
pub(super) fn idle_pause(
    config: &Config,
    store: &TaskStore,
    terminals: &TerminalService,
    open_shells: &Arc<OpenShells>,
    stages: &StageRunner,
    scheduler: &Arc<Scheduler>,
) -> Arc<IdlePause> {
    let (tasks, recording) = (store.tasks.clone(), store.tasks.clone());
    let settings = Arc::clone(&store.repos);
    let (runs, forgetting) = (stages.clone(), stages.clone());
    IdlePause::new(IdlePauseOptions {
        scheduler: Arc::clone(scheduler),
        minute_ms: config.idle_minute_ms,
        shells: Arc::new(terminals.clone()),
        open_shells: Arc::clone(open_shells),
        task_of: Arc::new(move |task_id: &str| {
            if is_task_ended(&tasks, task_id) {
                return None;
            }
            tasks.get_task(task_id).ok()
        }),
        minutes_of: Arc::new(move |task: &Task| {
            settings
                .settings_of(task.repo.as_deref())
                .agents
                .pause_idle_minutes()
        }),
        agent_runs: Arc::new(move |task_id: &str, terminal: &str| {
            runs.run.agent_runs(task_id, terminal)
        }),
        on_paused: Arc::new(move |task_id: &str, terminal: &str, payload: Value| {
            forgetting.run.forget_shell(task_id, terminal);
            let logged = recording.record_event(task_id, "agent.paused", payload, "system");
            if let Err(error) = logged {
                eprintln!("The pause of terminal {terminal} of {task_id} is not logged: {error}");
            }
        }),
    })
}

/// How many lines of its screen go with an agent that told of no turn.
const SCREEN_LINES: usize = 8;

/// The watch of agents that ended, or never came up, with nobody told.
pub(super) fn agent_gone(
    config: &Config,
    store: &TaskStore,
    terminals: &TerminalService,
    open_shells: &Arc<OpenShells>,
    stages: &StageRunner,
    scheduler: &Arc<Scheduler>,
) -> Arc<AgentGone> {
    let (runs, open, shown) = (stages.clone(), Arc::clone(open_shells), terminals.clone());
    let processes = terminals.clone();
    AgentGone::new(AgentGoneOptions {
        scheduler: Arc::clone(scheduler),
        minute_ms: config.idle_minute_ms,
        tasks: store.tasks.clone(),
        agent_runs: Arc::new(move |task_id: &str, terminal: &str| {
            runs.run.agent_runs(task_id, terminal)
        }),
        commands: Arc::new(move |task_id: &str, terminal: &str| {
            processes.commands(task_id, terminal)
        }),
        asleep: Arc::new(move |task_id: &str, terminal: &str| {
            open.is_paused(task_id, terminal)
                || open.waiting(task_id).iter().any(|name| name == terminal)
        }),
        screen_of: Arc::new(move |task_id: &str, terminal: &str| {
            shown.last_screen(task_id, terminal, SCREEN_LINES)
        }),
    })
}

/// Pins the git folders of each task worktree before the daemon's first git call in it: its
/// agent may have rewritten `.git` while the daemon was off. A main checkout is never isolated.
pub(super) fn pin_worktrees(store: &TaskStore, isolation: Option<&Isolation>) {
    let Some(isolation) = isolation else {
        return;
    };
    for task in store.tasks.list_tasks(None).unwrap_or_default() {
        if let Some(workspace) = task.workspace.as_deref()
            && task.main_checkout != Some(true)
        {
            isolation.pin_worktree(&task.id, Path::new(workspace));
        }
    }
}

fn io_error(error: TaskError) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

/// The task store of the data folder, loaded, and what shares it.
pub(super) fn task_store(config: &Config) -> std::io::Result<TaskStore> {
    let mut index =
        TaskIndex::open(&config.data_dir.join("index.sqlite")).map_err(std::io::Error::other)?;
    crate::start_privacy::prepare(&config.data_dir, &config.worktrees_dir, &mut index);
    let bus = EventBus::new();
    let jobs = Arc::new(Jobs::new(Some(Arc::clone(&bus)), system_clock()));
    // A folder that is gone does not stop the start: only repos.json that cannot be read does.
    let repos = Repos::with_options(RepoOptions {
        data_dir: config.data_dir.clone(),
        default_path: config.repo_dir.clone(),
        worktrees_dir: Some(config.worktrees_dir.clone()),
        tasks: None,
        now: system_clock(),
    })
    .map_err(std::io::Error::other)?;
    repos.set_trust_bus(Arc::clone(&bus));
    let settings = Arc::clone(&repos);
    let tasks = TaskService::new(TaskServiceOptions {
        data_dir: config.data_dir.clone(),
        index,
        bus: Arc::clone(&bus),
        now: None,
        settings_of: Some(Arc::new(move |repo| settings.stages_of(repo))),
        clock: None,
    });
    let versions = Arc::clone(&repos);
    tasks.set_version_of(Arc::new(move |repo| versions.stages_version(repo)));
    let limits = Arc::clone(&repos);
    let set_limits = |store: &mut Store| {
        store.subtask_limit_of = Some(Arc::new(move |repo| {
            limits.settings_of(repo).agents.open_subtasks_limit()
        }));
        Ok(())
    };
    tasks.with(set_limits).map_err(io_error)?;
    tasks.init().map_err(io_error)?;
    // The task service is made after the projects, which count its workspaces.
    let listing = tasks.clone();
    repos.set_tasks(Arc::new(move || {
        listing
            .list_tasks(None)
            .unwrap_or_default()
            .into_iter()
            .map(|task| TaskRef {
                repo: task.repo,
                workspace: task.workspace,
            })
            .collect()
    }));
    let signals = Arc::new(GenericSignals::new(tasks.clone(), None));
    Ok(TaskStore {
        signals,
        tasks,
        repos,
        jobs,
        bus,
    })
}

/// Agents write the last model call of a turn to their file just after its hook: seen up to 1 s
/// later on real Claude Code and Copilot files.
const USAGE_READ_DELAY: Duration = Duration::from_secs(2);

/// The hook service and the usage service it tells of each turn.
pub(super) fn hook_services(
    config: &Config,
    env: &Env,
    store: &TaskStore,
    stages: &StageRunner,
    open_shells: &Arc<OpenShells>,
    cells: &Cells,
) -> (Arc<HookService>, Arc<UsageService>) {
    let home = home_of(env);
    let usage = Arc::new(UsageService::new(UsageOptions {
        data_dir: config.data_dir.clone(),
        bus: Some(Arc::clone(&store.bus)),
        home: home.clone(),
        read_delay: USAGE_READ_DELAY,
    }));
    let (noted, seen) = (Arc::clone(open_shells), Arc::clone(&usage));
    let changed = Arc::clone(&cells.workspaces);
    let (idle, gone) = (Arc::clone(&cells.idle), Arc::clone(&cells.gone));
    let (notices, launches) = (Arc::clone(&cells.notices), stages.clone());
    let statuses = Arc::clone(store.signals.statuses());
    let hooks = Arc::new(HookService::new(
        store.tasks.clone(),
        Arc::new(stages.clone()),
        HookOptions {
            bus: Some(Arc::clone(&store.bus)),
            workspace_changed: Some(Arc::new(move |task_id: &str| {
                if let Some(workspaces) = changed.get() {
                    workspaces.touch(task_id);
                }
            })),
            session_seen: Some(Arc::new(
                move |task: &str, terminal: &str, agent: &str, session: &str| {
                    noted.note_session(task, terminal, agent, session);
                },
            )),
            signal_seen: Some(Arc::new(
                move |task: &str, terminal: &str, signal: Signal| {
                    launches.run.agent_reported(task, terminal);
                    statuses.note_hook(task, terminal, signal);
                    if let Some(idle) = idle.get() {
                        idle.note_signal(task, terminal, signal);
                    }
                    if let Some(gone) = gone.get() {
                        gone.note_hook(task, terminal);
                    }
                    if signal == Signal::Prompt
                        && let Some(notices) = notices.get()
                    {
                        notices.note_prompt(task, terminal);
                    }
                },
            )),
            usage_seen: Some(Arc::new(
                move |task: &str, stage: Option<&str>, agent: &str, transcript: &str| {
                    seen.seen(task, stage, agent, transcript);
                },
            )),
            home,
        },
    ));
    let limits = Arc::clone(&usage);
    let reset_of: ResetOf = Arc::new(move |agent: &str| reset_in(&limits.limits(), agent));
    store.signals.read_resets(Arc::clone(&reset_of));
    hooks.read_resets(reset_of);
    crate::agents::program_status::link_daemon(store.signals.statuses(), stages, &hooks);
    (hooks, usage)
}

/// The questions of subtasks to their parents, which go to the owner when no answer comes.
pub(super) fn questions(
    config: &Config,
    store: &TaskStore,
    terminals: &TerminalService,
    open_shells: &Arc<OpenShells>,
    stages: &StageRunner,
    scheduler: &Arc<Scheduler>,
) -> Arc<Questions> {
    let settings = Arc::clone(&store.repos);
    let shells = main_shells(store, terminals, open_shells, stages);
    Questions::new(QuestionsOptions {
        tasks: store.tasks.clone(),
        bus: Arc::clone(&store.bus),
        scheduler: Arc::clone(scheduler),
        minute_ms: config.idle_minute_ms,
        now: system_clock(),
        minutes_of: Arc::new(move |task: &Task| {
            settings
                .settings_of(task.repo.as_deref())
                .agents
                .ask_parent_minutes()
        }),
        reach_of: Arc::new(move |parent: &str| shells.reach_of(parent)),
    })
}

/// The typing queue, which types notice, question and answer lines into a receiver's main
/// terminal when it is idle.
pub(super) fn notice_queue(
    config: &Config,
    store: &TaskStore,
    terminals: &TerminalService,
    open_shells: &Arc<OpenShells>,
    stages: &StageRunner,
    scheduler: &Arc<Scheduler>,
) -> Arc<NoticeQueue> {
    NoticeQueue::new(NoticeOptions {
        scheduler: Arc::clone(scheduler),
        bus: Arc::clone(&store.bus),
        shells: Arc::new(main_shells(store, terminals, open_shells, stages)),
        tasks: Arc::new(store.tasks.clone()),
        data_dir: config.data_dir.clone(),
        stalls: Some(Stalls::of_projects(&store.repos, config.idle_minute_ms)),
    })
}

fn main_shells(
    store: &TaskStore,
    terminals: &TerminalService,
    open_shells: &Arc<OpenShells>,
    stages: &StageRunner,
) -> MainShells {
    MainShells {
        terminals: terminals.clone(),
        open_shells: Arc::clone(open_shells),
        stages: stages.clone(),
        tasks: store.tasks.clone(),
    }
}
