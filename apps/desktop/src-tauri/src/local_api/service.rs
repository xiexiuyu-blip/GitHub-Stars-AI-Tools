//! 控制文件锁串行化启停和口令轮换。持锁顺序为文件锁、监听器锁。
use super::*;

pub(super) const START_FAILED: &str = "本机服务未能启动，请检查端口后重试。";
pub(super) const SAVE_FAILED: &str = "设置未保存，仍使用之前的配置。";
pub(super) const STOPPED: &str = "本机服务未启动，请先开启本地接口。";
const INVALID: &str = "只读检索口令缺失或已失效，请重新复制口令，并更新助手配置。";
const UNAVAILABLE: &str = "只读检索暂不可用，请重新检测本地接口和资料库。";

impl Runtime {
    pub(super) fn active(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
    fn listening(&self, path: &Path) -> bool {
        self.active()
            && self.owner.as_ref().is_some_and(|owner| {
                crate::storage::DatabaseGeneration::capture(path).as_ref() == Ok(owner)
            })
    }
}

pub fn status(path: &Path) -> LocalApiStatus {
    let state = runtime().lock().ok();
    let control = read_control(path);
    LocalApiStatus {
        enabled: control["enabled"] == true,
        host: HOST.to_owned(),
        port: PORT,
        listening: state.is_some_and(|r| r.listening(path)),
        has_token: token_value(&control, "token").is_some(),
    }
}

pub fn set_enabled(path: &Path, enabled: bool) -> Result<LocalApiStatus, String> {
    configure(path, Some(enabled), loopback_addr(), write_control)?;
    Ok(status(path))
}

pub fn start_if_enabled(path: &Path) -> Result<(), String> {
    configure(path, None, loopback_addr(), write_control)
}

// None 只恢复已开启的服务。预先绑定失败时绝不发布新配置。
fn configure(
    path: &Path,
    requested: Option<bool>,
    addr: SocketAddr,
    write: impl FnOnce(&Path, &Value) -> Result<(), String>,
) -> Result<(), String> {
    let _lock = control_file::lock(&control_path(path)).map_err(|_| SAVE_FAILED)?;
    let original = try_read_control(path).map_err(|_| SAVE_FAILED)?;
    if requested.is_none() && original["enabled"] != true {
        return Ok(());
    }
    let enabled = requested.unwrap_or(true);
    let mut control = original.clone();
    control["enabled"] = json!(enabled);
    control["host"] = json!(HOST);
    control["port"] = json!(addr.port());
    if enabled && token_value(&control, "token").is_none() {
        control["token"] = json!(generate_token().map_err(|_| SAVE_FAILED)?);
    }
    let persist = || -> Result<(), String> {
        if original != control {
            write(path, &control).map_err(|_| SAVE_FAILED)?
        }
        Ok(())
    };
    if enabled {
        start_with(path.to_path_buf(), addr, persist)?;
    } else {
        let mut r = runtime().lock().map_err(|_| SAVE_FAILED)?;
        if r.active() && !r.listening(path) {
            return Err(SAVE_FAILED.into());
        }
        persist()?;
        stop(&mut r);
    }
    Ok(())
}

// 只探测此进程、此世代拥有的监听器，不接收外部 URL 或口令，不返回命中内容。
pub(crate) fn check_search(path: &Path) -> Result<(), String> {
    let r = runtime().lock().map_err(|_| STOPPED)?;
    if !r.listening(path) || !is_enabled(path) {
        return Err(STOPPED.into());
    }
    let control = try_read_control(path).map_err(|_| INVALID)?;
    let key = token_value(&control, "searchToken")
        .filter(|t| {
            t.len() == 64
                && t.bytes().all(|b| b.is_ascii_hexdigit())
                && Some(*t) != token_value(&control, "token")
                && Some(*t) != token_value(&control, "captureToken")
        })
        .ok_or(INVALID)?;
    match probe(r.address, key) {
        Ok(200) => Ok(()),
        Ok(401 | 403) => Err(INVALID.into()),
        _ => Err(UNAVAILABLE.into()),
    }
}

#[cfg(test)]
mod tests;
