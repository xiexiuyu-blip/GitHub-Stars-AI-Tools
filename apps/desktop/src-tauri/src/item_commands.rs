use crate::{
    auth,
    durable_followups::item::{self, Action, Progress},
    github, AppStorage,
};
use tauri::Emitter;

pub(crate) fn observe(app: tauri::AppHandle) {
    item::observe(move |id| {
        let _ = app.emit(item::CHANGED, id);
    });
}

#[tauri::command]
pub(crate) async fn get_item_progress(
    app_handle: tauri::AppHandle,
    account_id: String,
    repo_id: String,
) -> Result<Progress, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        item::read(storage.database_path(), &account_id, &repo_id)
    })
    .await
    .map_err(|_| "暂时无法读取项目进度")?
}

#[tauri::command]
pub(crate) async fn retry_item_step(
    app_handle: tauri::AppHandle,
    account_id: String,
    repo_id: String,
    step: Action,
    version: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        item::retry(
            storage.database_path(),
            &account_id,
            &repo_id,
            step,
            &version,
            |id, name| {
                let token = auth::require_github_token()?;
                let user = auth::verify_github_token(&token)?;
                if user.id.to_string() != account_id {
                    return Err(item::SWITCHED.into());
                }
                github::fetch_readme(&token, id, name)
            },
        )
    })
    .await
    .map_err(|_| "这一步没有完成，请稍后再试")?
}

#[test]
fn item_progress_permissions_match_generated_main_acl() {
    let acl: serde_json::Value =
        serde_json::from_str(include_str!("../gen/schemas/acl-manifests.json")).unwrap();
    let allow = &acl["__app-acl__"]["permissions"]["allow-gsat-commands"]["commands"]["allow"];
    for name in ["get_item_progress", "retry_item_step"] {
        assert!(include_str!("../permissions/gsat-commands.toml").contains(&format!("\"{name}\"")));
        assert!(allow.as_array().unwrap().iter().any(|v| v == name));
    }
}
