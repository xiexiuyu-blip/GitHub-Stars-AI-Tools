use super::*;
use std::fs;

#[test]
fn win01_unreadable_or_malformed_control_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("中文资料.sqlite");
    let path = control_path(&db);
    for previous in ["{synthetic-private-detail", "[]"] {
        fs::write(&path, previous).unwrap();
        assert!(!is_enabled(&db));
        let result = rotate_token(&db);
        assert!(result.is_err(), "读取失败不能当作首次配置");
        assert!(!result.unwrap_err().contains(previous));
        assert!(fs::read(&path).unwrap() == previous.as_bytes());
    }
}

#[test]
fn win01_rotation_does_not_remove_an_unrelated_staging_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("中文资料.sqlite");
    let old_staging = control_path(&db).with_extension("json.tmp");
    fs::write(&old_staging, b"unrelated").unwrap();
    let full = rotate_token(&db).unwrap();
    let capture = ensure_capture_token(&db).unwrap();
    let search = ensure_search_token(&db).unwrap();
    assert!(token(&db).as_ref() == Some(&full));
    assert!(capture_token(&db).as_ref() == Some(&capture));
    assert!(search_token(&db).as_ref() == Some(&search));
    assert!(fs::read(&old_staging).is_ok_and(|data| data == b"unrelated"));
}

#[test]
fn win01_failed_replace_leaves_no_staged_secret_and_preserves_destination() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("中文资料.sqlite");
    let path = control_path(&db);
    fs::create_dir(&path).unwrap();
    fs::write(path.join("keep"), b"previous").unwrap();
    let err = write_control(&db, &json!({"testMarker":"synthetic-private-detail"})).unwrap_err();
    assert!(!err.contains("synthetic-private-detail"));
    assert!(!err.contains(&dir.path().to_string_lossy()[..]));
    assert!(path.join("keep").is_file());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn win01_private_control_does_not_follow_links() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("db");
    let other = dir.path().join("other");
    fs::write(&other, br#"{"enabled":true}"#).unwrap();
    symlink(&other, control_path(&db)).unwrap();
    assert!(!is_enabled(&db));
    assert!(rotate_token(&db).is_err());
    assert!(fs::symlink_metadata(control_path(&db))
        .unwrap()
        .is_symlink());
    assert!(fs::read(&other).unwrap() == br#"{"enabled":true}"#);
}

#[cfg(windows)]
#[test]
fn win01_windows_control_acl_and_locked_replacement() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("中文 资料").join("db");
    let path = control_path(&db);
    let check_files = |expected: &str| {
        let names: std::collections::BTreeSet<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                assert!(entry.file_type().unwrap().is_file());
                entry.file_name()
            })
            .collect();
        assert_eq!(
            names,
            std::collections::BTreeSet::from([
                std::ffi::OsString::from("fox-stars-lab.local-api.json"),
                std::ffi::OsString::from("fox-stars-lab.local-api.lock"),
            ])
        );
        let lock = path.with_extension("lock");
        for file in [&path, &lock] {
            assert!(
                control_file::windows::current_user_only(&fs::File::open(file).unwrap()).unwrap()
            );
        }
        // 直接重读磁盘，不让生产读取路径先修好 DACL；失败时也不打印令牌。
        assert!(fs::read(&lock).unwrap().is_empty());
        let expected =
            serde_json::to_vec(&std::collections::BTreeMap::from([("token", expected)])).unwrap();
        assert!(fs::read(&path).unwrap() == expected);
    };
    let first = rotate_token(&db).unwrap();
    check_files(&first);
    let second = rotate_token(&db).unwrap();
    assert!(first != second);
    check_files(&second);
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let err = write_control(&db, &json!({"token":"fixture-only"})).unwrap_err();
    assert!(!err.contains("fixture-only") && !err.contains(&second));
    drop(locked);
    check_files(&second);
    assert!(token(&db).as_ref() == Some(&second));
    let third = rotate_token(&db).unwrap();
    assert!(second != third);
    check_files(&third);
}

#[cfg(windows)]
#[test]
fn win01_windows_reopening_legacy_control_protects_its_actual_dacl() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        GetSecurityInfo, SetSecurityInfo, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        DACL_SECURITY_INFORMATION, UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_READ, WRITE_DAC};

    let dir = tempfile::tempdir().unwrap();
    let path = control_path(&dir.path().join("db"));
    // 夹具无令牌；所有者使用当前令牌的 SID，不依赖管理员组或父目录默认所有者。
    let mut fixture = control_file::windows::create_private(&path).unwrap();
    std::io::Write::write_all(&mut fixture, b"{}").unwrap();
    drop(fixture);
    let file = fs::OpenOptions::new()
        .read(true)
        .access_mode(FILE_GENERIC_READ | WRITE_DAC)
        .open(&path)
        .unwrap();
    assert!(control_file::windows::current_user_only(&file).unwrap());
    // 让此合成文件可继承父目录权限，保留用户 ACE，再检验真实磁盘描述符的前后状态。
    let handle = file.as_raw_handle();
    let mut acl = null_mut();
    let mut sd = null_mut();
    unsafe {
        assert_eq!(
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut acl,
                null_mut(),
                &mut sd
            ),
            0
        );
        let result = SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            UNPROTECTED_DACL_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null(),
        );
        LocalFree(sd);
        assert_eq!(result, 0);
    }
    assert!(!control_file::windows::current_user_only(&file).unwrap());
    drop(file);
    assert_eq!(control_file::read(&path).unwrap(), json!({}));
    assert!(control_file::windows::current_user_only(&fs::File::open(&path).unwrap()).unwrap());
}

#[cfg(windows)]
#[test]
fn win01_windows_staging_acl_is_private_before_writing_any_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let staged = control_file::staging_file(dir.path()).unwrap();
    assert_eq!(staged.as_file().metadata().unwrap().len(), 0);
    assert!(control_file::windows::current_user_only(staged.as_file()).unwrap());
}
