use crate::desktop_lifecycle;
use rusqlite::Connection;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

fn wait_for(what: &str, mut satisfied: impl FnMut() -> tauri::Result<bool>) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        if satisfied().map_err(|e| e.to_string())? {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!("原生窗口状态未达到：{what}"));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn balances(path: &Path) -> Result<(i64, i64), String> {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| {
            db.query_row(
                "SELECT (SELECT count(*) FROM ai_jobs),(SELECT count(*) FROM ai_spend_requests)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .map_err(|e| e.to_string())
}

pub(super) fn cycles(app: &AppHandle, path: &Path) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("缺少原生主窗口")?;
    let identity = w.ns_window().map_err(|e| e.to_string())? as usize;
    if !app.manage(crate::jobs::start_worker(path, vec![])) {
        return Err("测试队列被重复装配".into());
    }
    let worker = app.state::<crate::jobs::Worker>();
    let before = balances(path)?;
    for _ in 0..2 {
        desktop_lifecycle::reopen(app);
        wait_for("显示与聚焦", || Ok(w.is_visible()? && w.is_focused()?))?;
        w.close().map_err(|e| e.to_string())?;
        wait_for("关窗后隐藏", || Ok(!w.is_visible()?))?;
        desktop_lifecycle::reopen(app);
        wait_for("原窗口唤回", || Ok(w.is_visible()? && w.is_focused()?))?;
        w.minimize().map_err(|e| e.to_string())?;
        wait_for("最小化", || w.is_minimized())?;
        desktop_lifecycle::reopen(app);
        wait_for("解除最小化", || {
            Ok(!w.is_minimized()? && w.is_focused()?)
        })?;
        let current = app.get_webview_window("main").ok_or("唤回时丢失主窗口")?;
        if app.webview_windows().len() != 1
            || current.ns_window().map_err(|e| e.to_string())? as usize != identity
            || !std::ptr::eq(worker.inner(), app.state::<crate::jobs::Worker>().inner())
            || balances(path)? != before
        {
            return Err("主窗口身份、数量或队列/请求账发生变化".into());
        }
    }
    w.close().map_err(|e| e.to_string())?;
    wait_for("隐藏后退出", || Ok(!w.is_visible()?))?;
    println!(
        "LIFECYCLE|cycles=2|windows=1|new_requests=0|hidden_exit=true|workers=1|pid={}",
        std::process::id()
    );
    Ok(())
}
