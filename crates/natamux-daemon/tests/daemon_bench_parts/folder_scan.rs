//! T-0396 A10: the slowest hook when the task folder scan meets it, and `list_changes` on a big
//! repository. Reports only; no targets here.

use std::sync::Arc;
use std::time::Duration;

use natamux_daemon::agents::hook_service::{HookOptions, HookService, NoStages};
use natamux_daemon::shared::event_bus::EventBus;
use natamux_daemon::tasks::service::{TaskService, TaskServiceOptions};
use natamux_git::changes::list_changes;
use natamux_git::test_support::{run_git, test_repo};
use natamux_store::task_files::write_task_file;
use natamux_store::task_index::TaskIndex;

use super::loads::{AGENTS_AT_ONCE, HookBench, PACE, bench_task, temp_dir, times_for};

const TASK_FILES: usize = 2_000;
/// Hooks per agent: at 20 ms each, about 7 s, so three or four 2 s windows of the folder scan.
const HOOKS: usize = 350;

/// The slowest hook in ms with 2,000 task files and `AGENTS_AT_ONCE` agents at the paced rate.
/// Every hook finds its task by working directory (`task_for_folder`) from the tasks in memory, and
/// the folder pass of 2,000 stats runs only on a miss or from a list call. The hooks of this
/// bench always hit, so the row shows that a hook does not wait for, or pay for, a scan.
pub fn hook_folder_scan_stall_max() -> f64 {
    let dir = temp_dir("folder-scan");
    for number in 1..=TASK_FILES {
        write_task_file(&dir, &bench_task(number)).unwrap();
    }
    let tasks = TaskService::new(TaskServiceOptions {
        data_dir: dir.clone(),
        index: TaskIndex::open(&dir.join("index.sqlite")).unwrap(),
        bus: EventBus::new(),
        now: None,
        settings_of: None,
        clock: None,
    });
    tasks.init().unwrap();
    let options = HookOptions {
        bus: None,
        workspace_changed: None,
        session_seen: None,
        signal_seen: None,
        usage_seen: None,
        home: dir.join("home"),
    };
    let service = Arc::new(HookService::new(tasks.clone(), Arc::new(NoStages), options));
    let bench = Arc::new(HookBench {
        service,
        workspaces: (1..=AGENTS_AT_ONCE)
            .map(|number| format!("/work/T-{number:04}"))
            .collect(),
        sessions: None,
    });
    let times = times_for(&bench, Some(PACE), HOOKS);
    tasks.close();
    std::fs::remove_dir_all(&dir).ok();
    times.max
}

/// p50 in ms of `list_changes` with line counts: 20,000 tracked files, 300 edited, 300 new.
pub fn changes_list_p50() -> f64 {
    changes_list(20_000, 300, 300)
}

/// p50 in ms of `list_changes` with line counts: `tracked` files, `edited` of them edited, `new`
/// untracked.
pub fn changes_list(tracked: usize, edited: usize, new: usize) -> f64 {
    let (root, repo) = test_repo();
    for index in 0..tracked {
        let folder = repo.join(format!("dir-{:03}", index % 200));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("file-{index}.txt"));
        std::fs::write(file, format!("line {index}\n")).unwrap();
    }
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["commit", "-m", "many files"]);
    for index in 0..edited {
        let file = repo.join(format!("dir-{:03}/file-{index}.txt", index % 200));
        std::fs::write(file, format!("line {index}\nedited\n")).unwrap();
    }
    for index in 0..new {
        std::fs::write(repo.join(format!("new-{index}.txt")), "new\n").unwrap();
    }
    let mut times = Vec::new();
    for _ in 0..7 {
        let start = std::time::Instant::now();
        let list = list_changes(&repo, true).unwrap();
        times.push(start.elapsed());
        assert_eq!(
            list.len(),
            edited + new,
            "the generated repository has its changes"
        );
    }
    drop(root);
    // The first run warms the file cache of git.
    let mut times: Vec<Duration> = times.split_off(1);
    times.sort();
    super::ms(times[times.len() / 2])
}
