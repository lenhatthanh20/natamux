//! The workspace service, the GitHub services and the idle pause of the daemon, wired to the
//! terminals and agents.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use natamux_agents::hooks::Signal;
use natamux_git::gh::default_run_gh;
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::task::Task;
use natamux_pty::Env;
use natamux_stages::notices::{AgentHere, NOTICE_TYPED, agent_here};
use natamux_store::task_index::TaskIndex;
use serde_json::{Value, json};

use super::{Cells, TaskStore};
use crate::agents::generic_signals::GenericSignals;
use crate::agents::hook_service::{HookOptions, HookService};
use crate::agents::idle_pause::{IdlePause, IdlePauseOptions, PausableShells};
use crate::agents::notices::{NoticeOptions, NoticeQueue, NoticeShells, NoticeTasks};
use crate::agents::question_rules::ParentReach;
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

/// The workspace service, which ends and types into the terminals and asks the agents for their
/// programs.
pub(super) fn workspace_service(
    config: &Config,
    store: &TaskStore,
    scheduler: &Arc<Scheduler>,
    terminals: &TerminalService,
    agents: &Arc<AgentRunner>,
    linker: &Arc<IssueLinker>,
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
    options.on_created = Some(Arc::new(move |task: &Task| {
        run_setup(task, &typing, &trust, &logging);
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

/// Types the setup script of a new worktree into its first terminal. A project whose commands
/// are not approved gets a line in the task's log instead.
fn run_setup(task: &Task, terminals: &TerminalService, repos: &Repos, tasks: &TaskService) {
    let Some(workspace) = task.workspace.as_deref().map(Path::new) else {
        return;
    };
    let Some(command) = setup_command(workspace, cfg!(windows)) else {
        return;
    };
    if !repos.is_trusted_in(task.repo.as_deref(), workspace) {
        let payload = json!({ "message": SETUP_SKIPPED });
        let logged = tasks.record_event(&task.id, WORKSPACE_WARNING_EVENT, payload, "system");
        if let Err(error) = logged {
            let id = &task.id;
            eprintln!("The skipped setup script of {id} is not logged: {error}");
        }
        return;
    }
    // A failed setup run is not a failed workspace.
    let _ = terminals.run(&task.id, &command, MAIN_TERMINAL, DEFAULT_SIZE);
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
    let noted = Arc::clone(open_shells);
    let seen = Arc::clone(&usage);
    let changed = Arc::clone(&cells.workspaces);
    let idle = Arc::clone(&cells.idle);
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
                    if let Some(idle) = idle.get() {
                        idle.note_signal(task, terminal, signal);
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
    let (runs, open, shells) = (stages.clone(), Arc::clone(open_shells), terminals.clone());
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
        reach_of: Arc::new(move |parent: &str| {
            let paused = open.agent_of(parent, MAIN_TERMINAL).is_some_and(|agent| {
                runs.run
                    .paused_session(parent, MAIN_TERMINAL, &agent)
                    .is_some()
            });
            ParentReach {
                has_agent: paused || runs.run.agent_runs(parent, MAIN_TERMINAL),
                main_open: shells.is_open(parent, MAIN_TERMINAL),
            }
        }),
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
        shells: Arc::new(MainShells {
            terminals: terminals.clone(),
            open_shells: Arc::clone(open_shells),
            stages: stages.clone(),
        }),
        tasks: Arc::new(store.tasks.clone()),
        data_dir: config.data_dir.clone(),
    })
}

/// The main terminal of a task, for the typing queue.
struct MainShells {
    terminals: TerminalService,
    open_shells: Arc<OpenShells>,
    stages: StageRunner,
}

impl NoticeShells for MainShells {
    fn agent_here(&self, task_id: &str) -> AgentHere {
        let run = &self.stages.run;
        let agent = self.open_shells.agent_of(task_id, MAIN_TERMINAL);
        let paused =
            agent.is_some_and(|agent| run.paused_session(task_id, MAIN_TERMINAL, &agent).is_some());
        // A held shell has no shell and no agent yet, but its stage starts the agent again
        // (T-0510 M9: a line owed at a restart was recorded as `none`, never typed).
        let comes_back = self.open_shells.is_held(task_id, MAIN_TERMINAL)
            || self
                .open_shells
                .restoring(task_id)
                .iter()
                .any(|(name, agent)| name == MAIN_TERMINAL && agent.is_some());
        let runs = run.agent_runs(task_id, MAIN_TERMINAL);
        // A paste while the agent loads is lost (T-0510 M9).
        let loading = self.terminals.ready_at(task_id, MAIN_TERMINAL).is_some();
        agent_here(paused, comes_back, runs, loading)
    }

    fn last_typed_at(&self, task_id: &str) -> Option<u64> {
        self.terminals.last_typed_at(task_id, MAIN_TERMINAL)
    }

    fn has_draft(&self, task_id: &str) -> bool {
        self.terminals.has_draft(task_id, MAIN_TERMINAL)
    }

    fn ready_at(&self, task_id: &str) -> Option<u64> {
        self.terminals.ready_at(task_id, MAIN_TERMINAL)
    }

    fn paste(&self, task_id: &str, line: &str) -> Result<(), String> {
        let pasted = self.terminals.paste(task_id, line, MAIN_TERMINAL);
        pasted.map_err(|error| error.to_string())
    }

    fn wake(&self, task_id: &str, line: &str) -> Result<bool, String> {
        let woken = self.stages.run.wake_paused(task_id, MAIN_TERMINAL, line);
        woken.map_err(|error| error.to_string())
    }
}

impl NoticeTasks for TaskService {
    fn task(&self, task_id: &str) -> Option<Task> {
        self.get_task(task_id).ok()
    }

    fn tasks(&self) -> Vec<Task> {
        self.list_tasks(None).unwrap_or_default()
    }

    fn subtasks(&self, task_id: &str) -> Vec<Task> {
        self.subtasks_of(task_id).unwrap_or_default()
    }

    fn events(&self, task_id: &str) -> Vec<StoredEvent> {
        self.list_events(task_id).unwrap_or_default()
    }

    fn record(&self, task_id: &str, payload: Value) -> Result<(), String> {
        // The app reads `updated_at` as the last activity and a finished task's end time.
        let logged = self.record_note(task_id, NOTICE_TYPED, payload, "system");
        logged.map(|_| ()).map_err(|error| error.to_string())
    }
}
