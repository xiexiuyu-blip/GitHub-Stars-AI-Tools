use crate::{
    commands::reading::work,
    discover_nl_search::{
        self as search,
        conditions::{self, Conditions, INVALID},
        Results, Verify,
    },
    reading::{self, network::Github},
};

fn confirmation(ok: bool, id: &str) -> Result<u64, String> {
    if !ok || !search::valid(id) {
        return Err("请先确认搜索。".into());
    }
    let epoch = reading::generation();
    search::live(id, epoch)?;
    Ok(epoch)
}
#[tauri::command]
pub(crate) async fn discover_intent(
    app_handle: tauri::AppHandle,
    text: String,
    previous: Option<Conditions>,
    request_id: String,
    confirmed: bool,
) -> Result<Conditions, String> {
    let epoch = confirmation(confirmed, &request_id)?;
    let handle = app_handle.clone();
    work(app_handle, move |_| {
        let config = crate::load_card_ai_config(&handle)
            .map_err(|_| conditions::unsent("还未配置 AI 服务"))?;
        conditions::derive(text.trim(), previous.as_ref(), &config, &|| {
            search::live(&request_id, epoch)
        })
    })
    .await
}
#[tauri::command]
pub(crate) async fn search_public_projects(
    app_handle: tauri::AppHandle,
    conditions: Option<Conditions>,
    request_id: String,
    confirmed: bool,
) -> Result<Results, String> {
    let epoch = confirmation(confirmed, &request_id)?;
    let plan = conditions.ok_or(INVALID)?;
    plan.validate()?;
    work(app_handle, move |s| {
        search::find(
            &Github::current(s.database_path())?,
            plan,
            &request_id,
            epoch,
        )
    })
    .await
}
#[tauri::command]
pub(crate) async fn verify_public_projects(
    app_handle: tauri::AppHandle,
    request: Verify,
) -> Result<Results, String> {
    if !request.confirmed || !search::valid(&request.request_id) {
        return Err(INVALID.into());
    }
    work(app_handle, move |s| {
        search::verify(&Github::current(s.database_path())?, request)
    })
    .await
}
#[tauri::command]
pub(crate) fn cancel_discovery(request_id: String) -> Result<(), String> {
    search::cancel(request_id)
}

use crate::discover::ownership::{self, Key, Mark};
#[tauri::command]
pub(crate) fn list_discovery_marks(
    app_handle: tauri::AppHandle,
    items: Vec<Key>,
) -> Result<Vec<Mark>, String> {
    if items.is_empty() {
        return Err(ownership::INVALID.into());
    }
    let s = crate::storage::AppStorage::from_app_handle(&app_handle)?;
    ownership::marks(&crate::v2_ops::open_db(s.database_path())?, items)
}
