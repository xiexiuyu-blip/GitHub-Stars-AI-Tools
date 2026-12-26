use super::*;
use crate::storage::{DatabaseGeneration, LibrarySwitch, SQLITE_DATABASE_FILE_NAME};
use std::process::Command;

#[test]
fn rework_process_cannot_rebind_its_original_generation() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(SQLITE_DATABASE_FILE_NAME);
    let owner = ProcessLibrary::claim(&db).unwrap();
    assert!(owner.generation().is_err(), "启动恢复获准前，不可开库");
    assert!(!db.exists());
    owner.activate(|_| Ok(())).unwrap();
    let first = owner.generation().unwrap().clone();
    assert!(first.enter().is_ok());
    let mut switch = LibrarySwitch::begin(&db, true).unwrap();
    switch.installing().unwrap();
    switch.restored();
    drop(switch);
    assert!(first.enter().is_err());
    assert!(owner.generation().unwrap().enter().is_err());
    assert!(
        DatabaseGeneration::capture(&db).is_err(),
        "旧进程按相同路径也不能重新绑定"
    );
    assert!(owner.activate(|_| Ok(())).is_err(), "不可二次激活跨世代");
}

#[test]
fn rework_only_approved_launch_may_create_a_missing_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(SQLITE_DATABASE_FILE_NAME);
    let owner = ProcessLibrary::claim(&db).unwrap();
    assert!(crate::AppStorage::from_owner(&owner).is_err());
    assert!(!db.exists());
    crate::AppStorage::bootstrap(&owner).unwrap();
    assert!(db.is_file());
    drop(crate::AppStorage::from_owner(&owner).unwrap());
    fs::remove_file(&db).unwrap();
    assert!(
        crate::AppStorage::from_owner(&owner).is_err(),
        "后台迟醒不能借常规开库路径重建"
    );
    assert!(!db.exists());
}

#[test]
fn rework_two_processes_never_own_the_same_library() {
    const CHILD: &str = "FSL_STORAGE_OWNER_TEST_CHILD";
    const NAME: &str =
        "storage::process_owner::tests::rework_two_processes_never_own_the_same_library";
    if let Some(temp) = std::env::var_os(CHILD) {
        let root = std::path::PathBuf::from(temp).canonicalize().unwrap();
        assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        assert!(root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("fsl-r3-owner-"));
        let db = root.join(SQLITE_DATABASE_FILE_NAME);
        let expected = std::env::var("FSL_STORAGE_OWNER_TEST_EXPECT").unwrap();
        assert_eq!(ProcessLibrary::claim(&db).is_ok(), expected == "available");
        assert!(!db.exists());
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("fsl-r3-owner-")
        .tempdir()
        .unwrap();
    let db = temp.path().join(SQLITE_DATABASE_FILE_NAME);
    let test_child = |expected| {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--test-threads=1"])
            .env(CHILD, temp.path())
            .env("FSL_STORAGE_OWNER_TEST_EXPECT", expected)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    };
    let owner = ProcessLibrary::claim(&db).unwrap();
    test_child("locked");
    owner.activate(|_| Ok(())).unwrap();
    test_child("locked");
    drop(owner);
    test_child("available");
    assert!(!db.exists());
}

#[test]
fn failed_activation_never_exposes_a_broken_library_or_starts_a_retry_loop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(SQLITE_DATABASE_FILE_NAME);
    crate::db::migrations::migrate_database(&path).unwrap();
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("ALTER TABLE github_recommendation_candidates RENAME COLUMN rationale_zh TO private_fixture").unwrap();
    let first = ProcessLibrary::claim(&path).unwrap();
    let err = crate::AppStorage::bootstrap(&first).unwrap_err();
    assert!(err.contains("rationale_zh"));
    assert!(!err.contains("private_fixture"));
    assert!(first.generation().is_err());
    assert!(crate::AppStorage::from_owner(&first).is_err());
    assert!(ProcessLibrary::claim(&path).is_err(), "本进程尚未退出");
    drop(first);

    c.execute_batch("ALTER TABLE github_recommendation_candidates RENAME COLUMN private_fixture TO rationale_zh").unwrap();
    drop(c);
    let next = ProcessLibrary::claim(&path).unwrap();
    crate::AppStorage::bootstrap(&next).unwrap();
    assert!(crate::AppStorage::from_owner(&next).is_ok());
}
