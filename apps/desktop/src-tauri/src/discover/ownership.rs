//! 本机来源与账号标记分别读取，结果只返回传入候选的状态。
use crate::{local_captures::delivery, reading::source::valid_name};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
pub const INVALID: &str = "无效的发现项目引用。";
const IO: &str = "未能核对本机收藏与收集状态。";
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Key {
    pub full_name: String,
    pub repo_id: Option<String>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub local: bool,
    pub local_id: Option<String>,
    pub inbox: bool,
    pub library: Option<String>,
}
pub fn local_urls(c: &Connection) -> Result<HashSet<String>, String> {
    let mut q = c.prepare(LOCAL).map_err(|_| IO)?;
    let data = q.query_map([], |r| r.get::<_, String>(0)).map_err(|_| IO)?;
    let mut result = HashSet::new();
    for url in data {
        for link in crate::capture::extract_links_from_text(&url.map_err(|_| IO)?) {
            if link.kind == "github_repo" {
                result.insert(link.normalized_url);
            }
        }
    }
    Ok(result)
}
const LOCAL: &str = "SELECT t.url,t.github_repository_id,c.id FROM local_targets t
 JOIN local_origins o ON o.target_id=t.id JOIN local_captures c ON c.id=o.source_id
 WHERE t.kind='项目' AND c.archived=0 ORDER BY c.rowid";
type State = HashMap<String, Option<String>>;
fn read(c: &Connection, sql: &str, account: Option<&str>) -> Result<State, String> {
    let mut q = c.prepare(sql).map_err(|_| IO)?;
    let mut rows = if account.is_some() {
        q.query(params![account])
    } else {
        q.query([])
    }
    .map_err(|_| IO)?;
    let mut map = State::new();
    while let Some(r) = rows.next().map_err(|_| IO)? {
        let s: String = r.get(0).map_err(|_| IO)?;
        let id: Option<String> = r.get(1).map_err(|_| IO)?;
        let library: Option<String> = r.get(2).map_err(|_| IO)?;
        let lower = s.to_ascii_lowercase();
        let slug = lower
            .strip_prefix("https://github.com/")
            .unwrap_or(&lower)
            .trim_end_matches('/');
        if valid_name(slug) {
            let name = slug.to_owned();
            map.insert(name.clone(), library.clone());
            if let Some(id) = id {
                map.insert(format!("#{id}"), library);
            } else {
                map.insert(format!("?{name}"), library);
            }
        }
    }
    Ok(map)
}
pub fn marks(c: &Connection, keys: Vec<Key>) -> Result<Vec<Mark>, String> {
    if keys.is_empty()
        || keys.len() > 256
        || keys.iter().any(|k| {
            !valid_name(&k.full_name)
                || k.repo_id.as_ref().is_some_and(|id| {
                    id.parse::<u64>()
                        .ok()
                        .is_none_or(|v| v == 0 || v.to_string() != *id)
                })
        })
    {
        return Err(INVALID.into());
    }
    let tx = c.unchecked_transaction().map_err(|_| IO)?;
    let mut local = read(&tx, LOCAL, None)?;
    for (id, source) in crate::local_captures::active_discoveries(&tx)? {
        local.insert(format!("#{id}"), Some(source));
    }
    let mut inbox = State::new();
    let mut mine = State::new();
    if let Some(id) = delivery::connected(&tx)? {
        inbox=read(&tx,"SELECT normalized_url,star_github_repository_id,NULL FROM inbox_items WHERE account_id=?1 AND status<>'archived'",Some(&id))?;
        mine=read(&tx,"SELECT full_name,github_repository_id,id FROM repositories WHERE account_id=?1 AND sync_status='active'",Some(&id))?;
    }
    let data = keys
        .into_iter()
        .map(|k| {
            let name = k.full_name.to_ascii_lowercase();
            let get = |m: &State| {
                match &k.repo_id {
                    Some(id) => m
                        .get(&format!("#{id}"))
                        .or_else(|| m.get(&format!("?{name}"))),
                    None => m.get(&name),
                }
                .cloned()
            };
            let local_id = match &k.repo_id {
                Some(id) => local.get(&format!("#{id}")),
                None => local.get(&name),
            }
            .cloned()
            .flatten();
            Mark {
                local: local_id.is_some(),
                local_id,
                inbox: get(&inbox).is_some(),
                library: get(&mine).flatten(),
            }
        })
        .collect();
    tx.commit().map_err(|_| IO)?;
    Ok(data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_original_multi_source_archived_stable_renamed_and_disconnected() {
        let dir = crate::spend_guard::testing::Dir::new();
        let c = crate::v2_ops::open_db(dir.path()).unwrap();
        c.execute_batch("BEGIN;
 INSERT INTO local_captures(id,title,body,source_url,platform,channel,note) VALUES('c','private','secret','','','',''),('d','old','','','','','');
 INSERT INTO local_targets(id,kind,url,label,github_repository_id) VALUES ('p','项目','https://github.com/org/tool','org/tool','12');
 INSERT INTO local_origins VALUES ('c','p'),('d','p');
 UPDATE local_captures SET archived=1 WHERE id='c';COMMIT;").unwrap();
        let check = |name: &str, id: Option<&str>| {
            marks(
                &c,
                vec![Key {
                    full_name: name.into(),
                    repo_id: id.map(String::from),
                }],
            )
            .unwrap()
            .remove(0)
        };
        assert!(check("new/name", Some("12")).local);
        assert!(!check("org/tool", Some("14")).local);
        assert!(check("org/tool", None).local);
        assert!(super::super::in_inbox(
            "https://github.com/org/tool",
            &local_urls(&c).unwrap()
        ));
        c.execute_batch("BEGIN;UPDATE local_captures SET archived=1; INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES ('5','e','fixture','2099-01-01');
 INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at) VALUES ('5:12','5','org','tool','org/tool','https://github.com/org/tool','2025');COMMIT;").unwrap();
        let m = check("new/name", Some("12"));
        assert!(!m.local);
        assert_eq!(m.library.as_deref(), Some("5:12"));
        c.execute_batch(
            "BEGIN;UPDATE github_accounts SET connection_status='disconnected';COMMIT;",
        )
        .unwrap();
        assert!(check("new/name", Some("12")).library.is_none());
    }
}
