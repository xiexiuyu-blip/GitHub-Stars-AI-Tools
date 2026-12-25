use crate::{
    commands::reading::work,
    discover_channels::{self, Request, Response},
    reading::{generation, network::Github},
};

#[tauri::command]
pub(crate) async fn discovery_channels(
    app_handle: tauri::AppHandle,
    request: Request,
) -> Result<Response, String> {
    request.validate()?;
    let epoch = generation();
    let handle = app_handle.clone();
    work(app_handle, move |s| {
        let path = s.database_path();
        if request.op == "draft" {
            let config = crate::load_card_ai_config(&handle)
                .map_err(|_| "还未配置 AI 服务，请先手工填写。")?;
            let draft = discover_channels::rules::draft(&config, request.text.trim(), epoch)?;
            return Ok(Response {
                draft: Some(draft),
                ..Default::default()
            });
        }
        let api = if matches!(request.op.as_str(), "preview" | "refresh") {
            Some(Github::current(path)?)
        } else {
            None
        };
        discover_channels::execute(
            path,
            request,
            epoch,
            api.as_ref()
                .map(|v| v as &dyn crate::discover_nl_search::remote::Api),
        )
    })
    .await
}
