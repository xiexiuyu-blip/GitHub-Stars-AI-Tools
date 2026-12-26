//! 真正的工作线程、快照编解码和事务，只替换已校验身份、网络和进度出口。
use super::*;
use crate::{storage::LibrarySwitch, test_scratch::Scratch, v2_ops};
use std::{cell::Cell, sync::mpsc};

fn user(id: u64) -> auth::GitHubUser {
    auth::GitHubUser {
        id,
        login: format!("tester{id}"),
        avatar_url: None,
        name: None,
        html_url: String::new(),
    }
}
fn handle(path: &std::path::Path) -> AppStorage {
    AppStorage::for_test(path.to_path_buf())
}
fn job_handle(path: &std::path::Path) -> AppStorage {
    handle(path).bind_github().unwrap()
}
fn sample(library: bool) -> (Scratch, String) {
    let path = Scratch::database();
    let s = handle(&path);
    v2_ops::ensure_ready(&path).unwrap();
    s.upsert_github_account(&user(1)).unwrap();
    let c = v2_ops::open_db(&path).unwrap();
    c.execute_batch("BEGIN;
        INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at)
            VALUES('1:9','1','demo','tool','demo/tool','https://github.com/demo/tool','2026-12-01');
        INSERT INTO annotations(repo_id,account_id,note_md,read_status) VALUES('1:9','1','远端','in_use');
        INSERT INTO tags(id,account_id,name) VALUES('old','1','旧标签');
        INSERT INTO repo_tags(repo_id,tag_id) VALUES('1:9','old');COMMIT;").unwrap();
    let snapshot = if library {
        serde_json::to_string(&s.export_repository_library_snapshot("1").unwrap()).unwrap()
    } else {
        serde_json::to_string(&s.export_annotation_snapshot("1").unwrap()).unwrap()
    };
    c.execute_batch(
        "BEGIN; UPDATE annotations SET note_md='本机',read_status='unread';
        DELETE FROM repo_tags;DELETE FROM tags;COMMIT;",
    )
    .unwrap();
    (path, snapshot)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    None,
    Disconnect,
    Reconnect,
    Switch,
    Replace,
}
fn change(path: &std::path::Path, how: Change) {
    let storage = handle(path);
    match how {
        Change::None => {}
        Change::Disconnect => storage.mark_github_accounts_disconnected().unwrap(),
        Change::Reconnect | Change::Switch => {
            storage.mark_github_accounts_disconnected().unwrap();
            storage
                .upsert_github_account(&user(if how == Change::Switch { 2 } else { 1 }))
                .unwrap();
        }
        Change::Replace => {
            // 同路径、同内容，只有资料库世代不同。
            let mut swap = LibrarySwitch::begin(path, false).unwrap();
            swap.installing().unwrap();
            swap.restored();
        }
    }
}
fn state(path: &std::path::Path) -> (Option<u64>, String, String, i64, i64) {
    let c = v2_ops::open_db(path).unwrap();
    let id = handle(path)
        .get_recent_github_account()
        .unwrap()
        .map(|u| u.id);
    c.query_row(
        "SELECT note_md,read_status,(SELECT count(*) FROM tags),(SELECT count(*) FROM repo_tags)
        FROM annotations WHERE repo_id='1:9'",
        [],
        |r| Ok((id, r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .unwrap()
}
fn import(
    job: &Request<'_>,
    library: bool,
    fetch: impl FnOnce(&str) -> Result<String, String>,
) -> Result<usize, String> {
    let req = ImportAnnotationGistRequest {
        gist_id: "abc".into(),
    };
    if library {
        job.import_repository_library(req, fetch)
            .map(|s| s.repository_count)
    } else {
        job.import_annotation(req, fetch)
            .map(|s| s.repository_count)
    }
}

#[test]
fn e231_gist_hanging_download_is_bound_to_one_connection_and_library() {
    let mut failures = Vec::new();
    for library in [false, true] {
        for how in [
            Change::None,
            Change::Disconnect,
            Change::Reconnect,
            Change::Switch,
            Change::Replace,
        ] {
            let (path, json) = sample(library);
            let storage = job_handle(&path);
            let (tx, started) = mpsc::sync_channel(0);
            let (release, rx) = mpsc::sync_channel(0);
            let worker = std::thread::spawn(move || {
                let success = Cell::new(false);
                let job = Request {
                    storage: &storage,
                    user: &user(1),
                    emit: &|ev| {
                        if ev.status == "succeeded" {
                            success.set(true)
                        }
                    },
                };
                let result = import(&job, library, |id| {
                    assert_eq!(id, "abc");
                    tx.send(()).unwrap();
                    rx.recv().unwrap();
                    Ok(json)
                });
                (result, success.get())
            });
            started.recv().unwrap();
            change(&path, how);
            let before = state(&path);
            release.send(()).unwrap();
            let (result, success) = worker.join().unwrap();
            let after = state(&path);
            println!("GIST library={library} change={how:?} success={success} before={before:?} after={after:?}");
            if how == Change::None {
                assert_eq!(result.unwrap(), 1);
                assert!(success);
                assert_eq!(after, (Some(1), "远端".into(), "in_use".into(), 1, 1));
            } else if result.is_ok() || success || after != before {
                failures.push((library, how));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "过期请求仍然成功或改动资料库 {failures:?}"
    );
}

#[test]
fn e231_gist_export_checks_before_send_and_after_return() {
    for library in [false, true] {
        for when in ["normal", "before", "after"] {
            let (path, _) = sample(library);
            let storage = job_handle(&path);
            let success = Cell::new(false);
            let job = Request {
                storage: &storage,
                user: &user(1),
                emit: &|ev| {
                    if ev.stage == "save" && when == "before" {
                        change(&path, Change::Disconnect);
                    }
                    if ev.status == "succeeded" {
                        success.set(true)
                    }
                },
            };
            let calls = Cell::new(0);
            let remote = |body: &str| {
                calls.set(calls.get() + 1);
                assert!(body.contains("本机"));
                if when == "after" {
                    change(&path, Change::Reconnect);
                }
                Ok(github::GistExportResult {
                    gist_id: "created".into(),
                    html_url: String::new(),
                })
            };
            let result = if library {
                job.export_repository_library(remote).map(|s| s.gist_id)
            } else {
                job.export_annotation(remote).map(|s| s.gist_id)
            };
            println!(
                "GIST upload library={library} change={when} sends={} success={}",
                calls.get(),
                success.get()
            );
            assert_eq!(calls.get(), u32::from(when != "before"));
            assert_eq!(success.get(), when == "normal");
            if when == "normal" {
                assert_eq!(result.unwrap(), "created")
            } else {
                assert!(result.is_err());
            }
        }
    }
}

#[test]
fn e231_gist_session_changes_after_parse_before_transaction() {
    for library in [false, true] {
        let (path, json) = sample(library);
        let storage = job_handle(&path);
        let before = state(&path);
        let job = Request {
            storage: &storage,
            user: &user(1),
            emit: &|ev| {
                if ev.stage == "save" {
                    change(&path, Change::Reconnect)
                }
                assert_ne!(ev.status, "succeeded");
            },
        };
        assert!(import(&job, library, |_| Ok(json)).is_err());
        assert_eq!(state(&path), before);
        // 错误账号在下载前被拒，排队期间的过期会话同样不取凭据。
        let storage = job_handle(&path);
        let job = Request {
            storage: &storage,
            user: &user(2),
            emit: &|_| panic!("身份不符不能返回进度"),
        };
        assert!(import(&job, library, |_| panic!("错误身份不能下载")).is_err());
        change(&path, Change::Switch);
        assert!(storage.check_github().is_err());
        assert_eq!(state(&path).0, Some(2));
    }
}

#[test]
fn e231_required_auth_ignores_stale_verification_and_401() {
    for how in [
        Change::Disconnect,
        Change::Reconnect,
        Change::Switch,
        Change::Replace,
    ] {
        let (path, _) = sample(false);
        let bound = job_handle(&path);
        change(&path, how);
        // 进入远端验真前就已失效的请求不再出站。
        assert!(crate::commands::accounts::verify_session(
            &bound,
            || panic!("旧请求被发出"),
            || panic!("误清凭据")
        )
        .is_err());
        for valid in [true, false] {
            let (path, _) = sample(false);
            let job = job_handle(&path);
            let result = crate::commands::accounts::verify_session(
                &job,
                || {
                    change(&path, how);
                    if valid {
                        Ok(user(1))
                    } else {
                        Err("HTTP 401".to_owned())
                    }
                },
                || panic!("误清新连接的凭据"),
            );
            assert!(result.is_err());
            let expected = match how {
                Change::Disconnect => None,
                Change::Switch => Some(2),
                _ => Some(1),
            };
            assert_eq!(state(&path).0, expected);
        }
    }
}
