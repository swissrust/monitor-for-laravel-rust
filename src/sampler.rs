use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use laravel::container::Inject;
use laravel::foundation::Host;

use crate::monitor::Monitor;
use crate::snapshot::{Sample, Snapshot};

/// The name of the tick that samples the process, for tests that run it with `app.tick`.
pub(crate) const TICK: &str = "monitor:sample";

const KEPT_FOR: Duration = Duration::from_secs(3600);

/// Samples the process's memory and runtime, and shares the snapshot with the other processes.
pub(crate) async fn sample(monitor: Inject<Monitor>) -> laravel::Result<()> {
    if let Some(host) = laravel::foundation::host() {
        monitor.name_role(role_of(&host));
    }

    let asked = Instant::now();
    let scheduler_delay = tokio::spawn(async move { asked.elapsed() })
        .await
        .unwrap_or_default();
    let runtime = tokio::runtime::Handle::current().metrics();
    let memory = memory_stats::memory_stats();

    monitor.record_sample(Sample {
        memory_bytes: memory.map(|memory| memory.physical_mem as u64),
        virtual_bytes: memory.map(|memory| memory.virtual_mem as u64),
        alive_tasks: runtime.num_alive_tasks() as u64,
        queue_depth: runtime.global_queue_depth() as u64,
        workers: runtime.num_workers() as u64,
        scheduler_delay_ms: scheduler_delay.as_secs_f64() * 1000.0,
        ..Sample::default()
    });

    let Some(directory) = monitor.directory() else {
        return Ok(());
    };
    let snapshot = monitor.snapshot();

    laravel::task::spawn_blocking(move || write(&directory, &snapshot)).await??;

    Ok(())
}

fn role_of(host: &Host) -> String {
    match host {
        Host::Server => "server".to_owned(),
        Host::Worker { connection, queues } => format!("worker {connection}:{}", queues.join(",")),
        Host::Command(name) => format!("command {name}"),
    }
}

fn write(directory: &Path, snapshot: &Snapshot) -> laravel::Result<()> {
    std::fs::create_dir_all(directory)?;

    let ignore = directory.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(ignore, "*\n")?;
    }

    // Written aside and renamed, so a reader never sees half a file.
    let file = directory.join(format!("{}.json", snapshot.process.id));
    let aside = directory.join(format!("{}.tmp", snapshot.process.id));
    std::fs::write(&aside, serde_json::to_vec(snapshot)?)?;
    std::fs::rename(aside, file)?;

    forget_dead_processes(directory);

    Ok(())
}

fn forget_dead_processes(directory: &Path) {
    let Ok(files) = std::fs::read_dir(directory) else {
        return;
    };

    for file in files.flatten() {
        if age_of(&file.path()).is_some_and(|age| age > KEPT_FOR)
            && file.file_name() != ".gitignore"
        {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// The snapshots of the other processes that reported within `fresh_for`.
pub(crate) fn read_others(directory: &Path, own_id: &str, fresh_for: Duration) -> Vec<Snapshot> {
    let Ok(files) = std::fs::read_dir(directory) else {
        return Vec::new();
    };

    let mut others: Vec<Snapshot> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .filter(|path| age_of(path).is_some_and(|age| age <= fresh_for))
        .filter_map(|path| serde_json::from_slice::<Snapshot>(&std::fs::read(path).ok()?).ok())
        .filter(|snapshot| snapshot.process.id != own_id)
        .collect();
    others.sort_by(|a, b| {
        a.process
            .role
            .cmp(&b.process.role)
            .then(a.process.pid.cmp(&b.process.pid))
    });

    others
}

fn age_of(path: &Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;

    Some(
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default(),
    )
}
