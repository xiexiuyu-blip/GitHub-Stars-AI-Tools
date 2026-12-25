use super::*;

#[test]
fn bind_before_publish_rollback_idempotence_rotation_restart_and_read_only_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lab.sqlite");
    crate::db::migrations::migrate_database(&path).unwrap();
    let db = v2_ops::open_db(&path).unwrap();
    let version = || {
        db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let before = version();
    let mut old = json!({"enabled":false,"future":{"test":1}});
    write_control(&path, &old).unwrap();
    assert_eq!(check_search(&path).unwrap_err(), STOPPED);

    let occupied = TcpListener::bind((HOST, 0)).unwrap();
    let addr = occupied.local_addr().unwrap();
    let set = |on| configure(&path, Some(on), addr, write_control);
    assert_eq!(set(true).unwrap_err(), START_FAILED);
    assert_eq!(read_control(&path), old);
    assert!(!status(&path).listening);
    drop(occupied);

    let failed = configure(&path, Some(true), addr, |_, _| {
        assert!(TcpListener::bind(addr).is_err());
        assert!(!is_enabled(&path));
        Err("fixture".into())
    });
    assert_eq!(failed.unwrap_err(), SAVE_FAILED);
    assert_eq!(read_control(&path), old);
    drop(TcpListener::bind(addr).unwrap());
    set(true).unwrap();
    let first = read_control(&path);
    assert_eq!(first["port"], addr.port());
    assert_eq!(first["future"], old["future"]);
    set(true).unwrap();
    assert!(status(&path).listening && is_enabled(&path));
    assert_eq!(first, read_control(&path));
    assert!(!status(&dir.path().join("other.sqlite")).listening);
    assert_eq!(
        configure(&path, Some(false), addr, |_, _| Err("fixture".into())).unwrap_err(),
        SAVE_FAILED
    );
    assert!(status(&path).listening);
    assert_eq!(first, read_control(&path));

    assert_eq!(check_search(&path).unwrap_err(), INVALID);
    let reader = ensure_search_token(&path).unwrap();
    check_search(&path).unwrap();
    let capture = rotate_capture_token(&path).unwrap();
    assert_eq!(probe(addr, &capture).unwrap(), 403);
    let key = rotate_search_token(&path).unwrap();
    assert_eq!(probe(addr, &reader).unwrap(), 401);
    assert_eq!(probe(addr, &key).unwrap(), 200);
    old = read_control(&path);
    old["searchToken"] = json!("invalid");
    write_control(&path, &old).unwrap();
    assert_eq!(check_search(&path).unwrap_err(), INVALID);
    assert_eq!(read_control(&path), old);
    let key = rotate_search_token(&path).unwrap();
    check_search(&path).unwrap();
    let saved = read_control(&path);
    stop(&mut runtime().lock().unwrap());
    assert!(!status(&path).listening && is_enabled(&path));
    configure(&path, None, addr, |_, _| panic!("重启不应重写配置")).unwrap();
    assert_eq!(search_token(&path), Some(key));
    check_search(&path).unwrap();
    assert_eq!(read_control(&path), saved);
    assert_eq!(before, version());
    assert_eq!(
        db.query_row("SELECT count(*) FROM ai_spend_requests", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    set(false).unwrap();
    set(false).unwrap();
    configure(&path, None, addr, write_control).unwrap();
    assert!(!status(&path).listening && !is_enabled(&path));
    assert_eq!(check_search(&path).unwrap_err(), STOPPED);
    drop(TcpListener::bind(addr).unwrap());
}
