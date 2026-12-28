use super::*;

#[test]
fn rc2_only_windows_sharing_and_lock_conflicts_retry_the_same_file() {
    for (windows, code, failures, expected) in [
        (true, 32, 2, 3),
        (true, 33, 1, 2),
        (true, 32, 8, 5),
        (true, 5, 2, 1),
        (false, 32, 1, 1),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write(&path, &json!({"old":true})).unwrap();
        let _guard = lock(&path).unwrap();
        let mut temp = staging_file(dir.path()).unwrap();
        temp.write_all(br#"{"old":false}"#).unwrap();
        temp.as_file().sync_all().unwrap();
        let staged = temp.path().to_owned();
        let mut count = 0;
        let result = replace(temp, &path, windows, |file, target| {
            assert_eq!(file.path(), staged);
            assert_eq!(read(target).unwrap()["old"], true);
            count += 1;
            if count <= failures {
                Err(tempfile::PersistError {
                    error: io::Error::from_raw_os_error(code),
                    file,
                })
            } else {
                file.persist(target)
            }
        });
        assert_eq!(count, expected);
        assert_eq!(result.is_ok(), failures < expected);
        assert_eq!(read(&path).unwrap()["old"], result.is_err());
        assert!(!staged.exists());
    }
}
