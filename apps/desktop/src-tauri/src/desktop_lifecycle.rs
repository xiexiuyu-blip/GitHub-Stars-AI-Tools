#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use tauri::Manager;

#[cfg(any(target_os = "macos", test))]
fn should_keep_window(is_mac: bool, label: &str, exiting: bool) -> bool {
    is_mac && label == "main" && !exiting
}

#[cfg(target_os = "macos")]
static EXITING: AtomicBool = AtomicBool::new(false);

pub(crate) fn restart(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    EXITING.store(true, Ordering::Release);
    app.request_restart();
}

pub(crate) fn window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    #[cfg(target_os = "macos")]
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if should_keep_window(true, window.label(), EXITING.load(Ordering::Acquire)) {
            // 隐藏失败也保住唯一窗口，避免留下无法从 Dock 唤回的进程。
            if window.hide().is_err() {
                let _ = window.show();
                let _ = window.set_focus();
            }
            api.prevent_close();
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, event);
}

#[cfg(target_os = "macos")]
pub(crate) fn reopen(app: &tauri::AppHandle) {
    if EXITING.load(Ordering::Acquire) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        if let Err(error) = window
            .show()
            .and_then(|()| window.unminimize())
            .and_then(|()| window.set_focus())
        {
            eprintln!("主窗口唤回失败：{error}");
        }
    }
}

pub(crate) fn run_event(app: &tauri::AppHandle, event: tauri::RunEvent) {
    if matches!(&event, tauri::RunEvent::Exit) {
        crate::commands::embedding_maintenance::shutdown();
    }
    #[cfg(target_os = "macos")]
    match event {
        tauri::RunEvent::ExitRequested { .. } => {
            EXITING.store(true, Ordering::Release);
        }
        tauri::RunEvent::Reopen { .. } => reopen(app),
        _ => (),
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_macos_main_window_stays_during_normal_close() {
        for (is_mac, label, exiting, keep) in [
            (true, "main", false, true),
            (true, "main", true, false),
            (true, "secondary", false, false),
            (false, "main", false, false),
            (false, "main", true, false),
        ] {
            assert_eq!(should_keep_window(is_mac, label, exiting), keep);
        }
    }
}
