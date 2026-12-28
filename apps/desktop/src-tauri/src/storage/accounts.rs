use super::connection::SqlStep;
use super::AppStorage;
use crate::auth::GitHubUser;
use rusqlite::{params, OptionalExtension};

const EXPIRED: &str = "GitHub 连接或资料库已变化，这次操作已停止。请确认账号后重试。";

pub(super) struct GitHubSession {
    account: String,
    epoch: u64,
}

impl AppStorage {
    // 在加入后台队列前绑定。只有真正读库、写库时进入活动世代。
    pub(crate) fn bind_github(mut self) -> Result<Self, String> {
        let epoch = self.generation.github_epoch()?;
        let account = self.read(|db| crate::local_captures::delivery::require(db))?;
        self.github_session = Some(GitHubSession { account, epoch });
        self.check_github()?;
        Ok(self.into_idle_handle())
    }

    pub(crate) fn is_current_github_account(&self, id: &str) -> Result<bool, String> {
        self.read(|db| Ok(crate::local_captures::delivery::connected(db)?.as_deref() == Some(id)))
    }

    pub(crate) fn check_github(&self) -> Result<&str, String> {
        let session = self.github_session.as_ref().ok_or(EXPIRED)?;
        self.read(|_| Ok(()))?;
        Ok(&session.account)
    }

    // 必须在对应读快照或拿到 IMMEDIATE 写锁后调用。换库和断连重登均会使旧命令失效。
    pub(crate) fn check_session_in(
        &self,
        db: &rusqlite::Connection,
        account: Option<&str>,
    ) -> Result<(), String> {
        if let Some(session) = &self.github_session {
            if account.is_some_and(|a| a != session.account)
                || crate::local_captures::delivery::connected(db)?.as_deref()
                    != Some(session.account.as_str())
                || self.generation.github_epoch()? != session.epoch
            {
                return Err(EXPIRED.into());
            }
        }
        Ok(())
    }

    pub fn upsert_github_account(&self, user: &GitHubUser) -> Result<(), String> {
        self.write(|tx| {
            // 只有本次登录保持连接。保留其他账号的更新时间，确保离线资料库仍能区分归属。
            tx.execute("UPDATE github_accounts SET connection_status='disconnected'
                WHERE connection_status='connected' AND id<>?1",[user.id.to_string()]).at("切换账号")?;
            tx.execute(
                "INSERT INTO github_accounts (id, login, avatar_url, token_ref, connection_status, updated_at)
                 VALUES (?1, ?2, ?3, 'macos-keychain:github-pat', 'connected',
                   strftime('%Y-%m-%dT%H:%M:%fZ',max(julianday('now'),
                     coalesce((SELECT max(julianday(updated_at)) FROM github_accounts),0)+1.0/86400000)))
                 ON CONFLICT(id) DO UPDATE SET
                   login = excluded.login,
                   avatar_url = excluded.avatar_url,
                   token_ref = excluded.token_ref,
                   connection_status = excluded.connection_status,
                   updated_at = excluded.updated_at",
                params![user.id.to_string(), user.login, user.avatar_url],
            )
            .at("保存 GitHub 账号")?;
            self.generation.advance_github_epoch()
        })
    }

    pub fn mark_github_accounts_disconnected(&self) -> Result<(), String> {
        self.write(|tx| {
            tx.execute(
                "UPDATE github_accounts
                 SET connection_status = 'disconnected'
                 WHERE connection_status = 'connected'",
                [],
            )
            .at("更新 GitHub 账号断开状态")?;
            self.generation.advance_github_epoch()
        })
    }

    pub fn get_recent_github_account(&self) -> Result<Option<GitHubUser>, String> {
        self.read(|db| {
            let account = db
                .query_row(
                    "SELECT id, login, avatar_url FROM github_accounts
                     WHERE connection_status = 'connected' ORDER BY updated_at DESC LIMIT 1",
                    [],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .optional()
                .at("SQLite GitHub 账号解析失败")?;
            let Some((id, login, avatar_url)) = account else {
                return Ok(None);
            };
            let id = id
                .parse::<u64>()
                .map_err(|_| "SQLite GitHub 账号 ID 解析失败".to_owned())?;
            Ok(Some(GitHubUser {
                id,
                html_url: format!("https://github.com/{login}"),
                login,
                name: None,
                avatar_url,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_account_reads_unsigned_id_but_does_not_trim_it() {
        let scratch = crate::test_scratch::Scratch::database();
        let storage = AppStorage::for_test(scratch.to_path_buf());
        storage.migrate().expect("建测试库");
        storage
            .upsert_github_account(&GitHubUser {
                id: u64::MAX,
                login: "O'Neil".into(),
                name: Some("不缓存".into()),
                avatar_url: None,
                html_url: String::new(),
            })
            .expect("写入无符号账号 ID");

        let user = storage.get_recent_github_account().unwrap().unwrap();
        assert_eq!(user.id, u64::MAX);
        assert_eq!(user.name, None);
        assert_eq!(user.avatar_url, None);
        assert_eq!(user.html_url, "https://github.com/O'Neil");

        storage
            .write(|tx| {
                tx.execute("UPDATE github_accounts SET id = ?1", [" 42 "])
                    .at("写入无效测试账号 ID")?;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            storage.get_recent_github_account().err().as_deref(),
            Some("SQLite GitHub 账号 ID 解析失败")
        );
    }
}
