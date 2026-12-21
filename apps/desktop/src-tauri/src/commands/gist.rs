use crate::background::run_background_task_with_failure_progress;
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{auth, github, storage};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistAnnotationExportSummary {
    gist_id: String,
    html_url: String,
    tag_count: usize,
    repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistAnnotationImportSummary {
    tag_count: usize,
    repository_count: usize,
    skipped_repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistRepositoryLibraryExportSummary {
    gist_id: String,
    html_url: String,
    tag_count: usize,
    repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistRepositoryLibraryImportSummary {
    tag_count: usize,
    repository_count: usize,
    created_repository_count: usize,
    updated_repository_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportAnnotationGistRequest {
    gist_id: String,
}

#[tauri::command]
pub(crate) async fn export_annotation_gist(
    app_handle: tauri::AppHandle,
) -> Result<GistAnnotationExportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 注解导出",
        progress_handle,
        "export-annotation-gist",
        "backup",
        move || export_annotation_gist_worker(app_handle),
    )
    .await
}

fn export_annotation_gist_worker(
    app_handle: tauri::AppHandle,
) -> Result<GistAnnotationExportSummary, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "prepare",
            1,
            4,
            "正在读取本地注解快照",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let snapshot = storage.export_annotation_snapshot(&account_id)?;
    let tag_count = snapshot.tags.len();
    let repository_count = snapshot.repositories.len();
    let snapshot_json = serde_json::to_string_pretty(&snapshot)
        .map_err(|error| format!("注解快照序列化失败：{error}"))?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "save",
            2,
            4,
            format!("正在创建 Gist 备份：{tag_count} 个标签，{repository_count} 条仓库注解"),
            Some("GitHub Gist".to_owned()),
        ),
    );
    let gist = github::create_annotation_gist(&token, &snapshot_json)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "export-annotation-gist",
            "backup",
            4,
            4,
            format!("注解已导出到 Gist {}", gist.gist_id),
        ),
    );

    Ok(GistAnnotationExportSummary {
        gist_id: gist.gist_id,
        html_url: gist.html_url,
        tag_count,
        repository_count,
    })
}

#[tauri::command]
pub(crate) async fn import_annotation_gist(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistAnnotationImportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 注解导入",
        progress_handle,
        "import-annotation-gist",
        "backup",
        move || import_annotation_gist_worker(app_handle, request),
    )
    .await
}

fn import_annotation_gist_worker(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistAnnotationImportSummary, String> {
    let gist_id = request.gist_id.trim().to_owned();
    if gist_id.is_empty() {
        return Err("请输入 Gist ID".to_owned());
    }
    let gist_label = format!("Gist {gist_id}");
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some(gist_label.clone()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "fetch",
            1,
            4,
            "正在读取 Gist 备份",
            Some(gist_label.clone()),
        ),
    );
    let snapshot_json = github::fetch_annotation_gist(&token, &gist_id)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "parse",
            2,
            4,
            "正在解析 Gist 注解快照",
            Some(gist_label.clone()),
        ),
    );
    let snapshot = serde_json::from_str::<storage::AnnotationSnapshot>(&snapshot_json)
        .map_err(|error| format!("注解快照解析失败：{error}"))?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "save",
            3,
            4,
            "正在写入本地注解数据库",
            Some(gist_label.clone()),
        ),
    );
    let summary = storage.import_annotation_snapshot(&account_id, &snapshot)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "import-annotation-gist",
            "backup",
            4,
            4,
            format!(
                "注解已导入：{} 个标签，{} 条仓库注解",
                summary.tag_count, summary.repository_count
            ),
        ),
    );

    Ok(GistAnnotationImportSummary {
        tag_count: summary.tag_count,
        repository_count: summary.repository_count,
        skipped_repository_count: summary.skipped_repository_count,
    })
}

#[tauri::command]
pub(crate) async fn export_repository_library_gist(
    app_handle: tauri::AppHandle,
) -> Result<GistRepositoryLibraryExportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 仓库清单导出",
        progress_handle,
        "export-repository-library-gist",
        "backup",
        move || export_repository_library_gist_worker(app_handle),
    )
    .await
}

fn export_repository_library_gist_worker(
    app_handle: tauri::AppHandle,
) -> Result<GistRepositoryLibraryExportSummary, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.upsert_github_account(&user)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "prepare",
            1,
            4,
            "正在读取本地仓库清单",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let snapshot = storage.export_repository_library_snapshot(&account_id)?;
    let tag_count = snapshot.tags.len();
    let repository_count = snapshot.repositories.len();
    let snapshot_json = serde_json::to_string_pretty(&snapshot)
        .map_err(|error| format!("仓库快照序列化失败：{error}"))?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "save",
            2,
            4,
            format!("正在创建 Gist 备份：{repository_count} 个仓库，{tag_count} 个标签"),
            Some("GitHub Gist".to_owned()),
        ),
    );
    let gist = github::create_repository_library_gist(&token, &snapshot_json)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "export-repository-library-gist",
            "backup",
            4,
            4,
            format!("仓库清单已导出到 Gist {}", gist.gist_id),
        ),
    );

    Ok(GistRepositoryLibraryExportSummary {
        gist_id: gist.gist_id,
        html_url: gist.html_url,
        tag_count,
        repository_count,
    })
}

#[tauri::command]
pub(crate) async fn import_repository_library_gist(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistRepositoryLibraryImportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 仓库清单导入",
        progress_handle,
        "import-repository-library-gist",
        "backup",
        move || import_repository_library_gist_worker(app_handle, request),
    )
    .await
}

fn import_repository_library_gist_worker(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistRepositoryLibraryImportSummary, String> {
    let gist_id = request.gist_id.trim().to_owned();
    if gist_id.is_empty() {
        return Err("请输入 Gist ID".to_owned());
    }
    let gist_label = format!("Gist {gist_id}");
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some(gist_label.clone()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "fetch",
            1,
            4,
            "正在读取 Gist 仓库清单",
            Some(gist_label.clone()),
        ),
    );
    let snapshot_json = github::fetch_repository_library_gist(&token, &gist_id)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "parse",
            2,
            4,
            "正在解析 Gist 仓库快照",
            Some(gist_label.clone()),
        ),
    );
    let snapshot = serde_json::from_str::<storage::RepositoryLibrarySnapshot>(&snapshot_json)
        .map_err(|error| format!("仓库快照解析失败：{error}"))?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.upsert_github_account(&user)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "save",
            3,
            4,
            "正在写入本地仓库清单",
            Some(gist_label.clone()),
        ),
    );
    let summary = storage.import_repository_library_snapshot(&account_id, &snapshot)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "import-repository-library-gist",
            "backup",
            4,
            4,
            format!(
                "仓库清单已导入：新增 {} 个，更新 {} 个",
                summary.created_repository_count, summary.updated_repository_count
            ),
        ),
    );

    Ok(GistRepositoryLibraryImportSummary {
        tag_count: summary.tag_count,
        repository_count: summary.repository_count,
        created_repository_count: summary.created_repository_count,
        updated_repository_count: summary.updated_repository_count,
    })
}
