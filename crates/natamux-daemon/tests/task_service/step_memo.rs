//! The resolved steps are kept per (settings version, stage list of the task).

use std::sync::atomic::{AtomicUsize, Ordering};

use natamux_proto::stages::catalog::full_pipeline;
use natamux_proto::stages::schema::{Gate, StageKind};

use super::*;

#[test]
fn gives_the_same_steps_for_the_same_version_and_new_steps_after_a_change() {
    let fx = Fixture::new();
    let (shared, settings_of) = live_settings(full_pipeline());
    let service = fx.make(Some(settings_of));
    let version = Arc::new(AtomicUsize::new(1));
    let seen = Arc::clone(&version);
    service.set_version_of(Arc::new(move |_| seen.load(Ordering::SeqCst).to_string()));
    let task = create(&service, "A");

    let first = service.steps_of(&task).unwrap();
    let again = service.steps_of(&task).unwrap();
    assert!(Arc::ptr_eq(&first, &again));

    let mut changed = full_pipeline();
    changed.insert(
        0,
        Step::Stage(Stage::new("extra", StageKind::Agent, Gate::Auto)),
    );
    for step in &mut changed {
        if let Step::Stage(stage) = step
            && stage.id == "context"
        {
            stage.name = Some("Renamed".into());
        }
    }
    *shared.lock().unwrap() = changed;
    // The same version still gives the kept steps; a new version gives the new ones.
    assert!(Arc::ptr_eq(&first, &service.steps_of(&task).unwrap()));
    version.store(2, Ordering::SeqCst);
    let next = service.steps_of(&task).unwrap();
    // Resolved again. The task names its own stages, so the added one is not among them.
    assert!(!Arc::ptr_eq(&first, &next));
    assert_eq!(stage_of(&next, "context").name.as_deref(), Some("Renamed"));
    assert_ne!(stage_of(&first, "context").name.as_deref(), Some("Renamed"));
}

// Regression (T-0438 review): the file changed while the steps were read; they were kept under
// the old version, and served again when the file went back to it.
#[test]
fn steps_read_while_the_version_changes_are_not_kept() {
    let fx = Fixture::new();
    let version = Arc::new(AtomicUsize::new(1));
    let bump = Arc::clone(&version);
    let settings_of: SettingsOf = Arc::new(move |_| {
        // The file is saved after the version was read and before the stages are.
        bump.store(2, Ordering::SeqCst);
        full_pipeline()
    });
    let service = fx.make(Some(settings_of));
    let seen = Arc::clone(&version);
    service.set_version_of(Arc::new(move |_| seen.load(Ordering::SeqCst).to_string()));
    let task = create(&service, "A");

    version.store(1, Ordering::SeqCst);
    let first = service.steps_of(&task).unwrap();
    // The file went back to version 1: the steps read at version 2 must not be served for it.
    version.store(1, Ordering::SeqCst);
    let again = service.steps_of(&task).unwrap();
    assert!(!Arc::ptr_eq(&first, &again));
}
