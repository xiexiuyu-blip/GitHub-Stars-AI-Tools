use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

#[test]
fn disabled_waits_for_config_while_enabled_observes_work_and_shutdown() {
    let wake = Wake::default();
    let enabled = AtomicBool::new(false);
    let (tx, rx) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            wake.run(Duration::from_millis(10), || {
                let active = enabled.load(Ordering::SeqCst);
                tx.send(active).unwrap();
                Some(active)
            })
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)), Ok(false));
        wake.update(|s| s.work += 1);
        let asleep = rx.recv_timeout(Duration::from_millis(90));
        enabled.store(true, Ordering::SeqCst);
        wake.update(|s| s.settings += 1);
        let resumed = rx.recv_timeout(Duration::from_secs(3));
        let next = rx.recv_timeout(Duration::from_secs(3));
        wake.update(|s| s.closed = true);
        assert!(asleep.is_err());
        assert_eq!(resumed, Ok(true));
        assert_eq!(next, Ok(true));
    });
}

#[test]
fn notification_between_read_and_wait_is_not_lost() {
    let wake = Wake::default();
    let mut count = 0;
    wake.run(Duration::from_secs(60), || {
        count += 1;
        if count > 1 {
            return None;
        }
        wake.update(|s| s.settings += 1);
        Some(false)
    });
    assert_eq!(count, 2);
}

#[test]
fn only_retired_generation_wakes_dormant_worker() {
    use crate::storage::{DatabaseGeneration, LibrarySwitch};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let generation = DatabaseGeneration::capture(&path).unwrap();
    generation
        .on_retire(|| {
            COUNT.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    drop(LibrarySwitch::begin(&path, false).unwrap());
    assert_eq!(COUNT.load(Ordering::SeqCst), 0);
    let mut switch = LibrarySwitch::begin(&path, false).unwrap();
    switch.installing().unwrap();
    switch.restored();
    drop(switch);
    assert_eq!(COUNT.load(Ordering::SeqCst), 1);
    assert!(generation.enter().is_err());
}
