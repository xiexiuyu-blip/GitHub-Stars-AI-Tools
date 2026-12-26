//! 仅供隔离的浏览器子进程。沿实际公开核实、分段、调度、缓存和试用写入链路运行。
use super::{
    cache, generation,
    scheduler::{
        self,
        tests::{Public, Stub},
    },
    source,
};
use crate::{jobs, v2_ops::open_db};
use serde_json::{json, Value};
use std::{path::Path, sync::atomic::Ordering};

pub(crate) fn run(path: &Path, cmd: &str, args: Value) -> Result<Value, String> {
    let api = Public {
        fixture: args["fixture"].as_u64().unwrap_or(0).min(17) as usize,
    };
    let model = Stub {
        broken: args["broken"] == true,
        ..Default::default()
    };
    let doc = || {
        source::require(
            path,
            args["documentId"].as_str().unwrap(),
            args["revision"].as_str().unwrap(),
        )
    };
    match cmd {
        "reader_seed" => {
            jobs::set_on_demand_budget(&jobs::queue_control_path(path), 300_000)?;
            crate::local_captures::seed_for_restore(path);
            if args["origin"] == true {
                crate::local_captures::seed_project(path, "origin", "canonical");
                let mut c = open_db(path)?;
                let tx = c.transaction().unwrap();
                let target: String = tx
                    .query_row(
                        "SELECT id FROM local_targets WHERE label='fox/canonical'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                crate::local_captures::confirm_project(
                    &tx,
                    &target,
                    "https://github.com/fox/canonical",
                    "42",
                )?;
                tx.commit().unwrap();
            }
            Ok(Value::Null)
        }
        "open_reading" => {
            let mut r: source::SourceRef =
                serde_json::from_value(args["sourceRef"].clone()).unwrap();
            if args["offline"] == true {
                r.cached_only = true
            }
            let hidden = source::tests::Fake {
                name: r.full_name.clone(),
                private: true,
                text: String::new(),
            };
            let backend: &dyn super::network::PublicApi = if args["private"] == true {
                &hidden
            } else {
                &api
            };
            let d = cache::load(path, &r, Some(backend), generation())?;
            Ok(json!(scheduler::view(path, &d)?))
        }
        "load_reading_image" => {
            let doc = doc()?;
            let u = &doc
                .images
                .get(args["index"].as_u64().unwrap() as usize)
                .ok_or("无图片")?
                .url;
            Ok(json!(u.path()))
        }
        "read_segments" => {
            let request =
                serde_json::from_value(args["request"].clone()).map_err(|e| e.to_string())?;
            let result = scheduler::read(path, request, &api, &model)?;
            Ok(json!({"rows":result,"sends":model.calls.load(Ordering::SeqCst)}))
        }
        "cancel_reading" => Ok(json!(scheduler::cancel(
            args["requestId"].as_str().unwrap().into()
        ))),
        "clear_reading_cache" => {
            cache::clear(path, args["confirmed"] == true)?;
            Ok(Value::Null)
        }
        "star_reading_project" => {
            let doc = doc()?;
            assert_eq!(doc.owner.as_deref(), Some("1"));
            assert_eq!(args["accountId"], "1");
            assert_eq!(args["confirmed"], true);
            let s = &doc.source;
            let mut c = open_db(path)?;
            let tx = c.transaction().unwrap();
            let (owner, repo) = s.full_name.split_once('/').unwrap();
            tx.execute("INSERT OR IGNORE INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at,github_starred)
          VALUES('1:'||?1,'1',?2,?3,?4,'https://github.com/'||?4,'2026-12-01',1)",rusqlite::params![s.repo_id,owner,repo,s.full_name]).unwrap();
            tx.commit().unwrap();
            Ok(
                json!({"status":"imported","repositoryId":format!("1:{}",s.repo_id),"githubStarred":true,"githubRepositoryId":s.repo_id}),
            )
        }
        "set_library_reading" => Ok(json!(crate::library_view::set_library_reading(
            path,
            &serde_json::from_value::<Vec<String>>(args["ids"].clone()).unwrap(),
            args["group"].as_str().unwrap()
        )?)),
        _ => Err("未知测试命令".into()),
    }
}
