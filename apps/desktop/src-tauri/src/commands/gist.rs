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

// 只把验真、远程收发和进度出口作为边界，导入和导出使用同一个本地句柄。
async fn run_gist<T: Send + 'static>(
    app_handle: tauri::AppHandle,
    label: &'static str,
    id: &'static str,
    worker: impl FnOnce(&Request<'_>, &str) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?.bind_github()?;
    run_background_task_with_failure_progress(label, app_handle.clone(), id, "backup", move || {
        storage.check_github()?;
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                id,
                "backup",
                "auth",
                0,
                4,
                "正在确认 GitHub 连接",
                Some("GitHub Gist".into()),
            ),
        );
        let token = auth::require_github_token()?;
        storage.check_github()?;
        let user = auth::verify_github_token(&token)?;
        let job = Request {
            storage: &storage,
            user: &user,
            emit: &|e| emit_task_progress(&app_handle, e),
        };
        worker(&job, &token)
    })
    .await
}

struct Request<'a> {
    storage: &'a AppStorage,
    user: &'a auth::GitHubUser,
    emit: &'a dyn Fn(TaskProgressEvent),
}
#[tauri::command]
pub(crate) async fn export_annotation_gist(
    app_handle: tauri::AppHandle,
) -> Result<GistAnnotationExportSummary, String> {
    run_gist(
        app_handle,
        "Gist 注解导出",
        "export-annotation-gist",
        move |job, token| {
            job.export_annotation(|input| github::create_annotation_gist(token, input))
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn import_annotation_gist(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistAnnotationImportSummary, String> {
    run_gist(
        app_handle,
        "Gist 注解导入",
        "import-annotation-gist",
        move |job, token| {
            job.import_annotation(request, |input| github::fetch_annotation_gist(token, input))
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn export_repository_library_gist(
    app_handle: tauri::AppHandle,
) -> Result<GistRepositoryLibraryExportSummary, String> {
    run_gist(
        app_handle,
        "Gist 仓库清单导出",
        "export-repository-library-gist",
        move |job, token| {
            job.export_repository_library(|input| {
                github::create_repository_library_gist(token, input)
            })
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn import_repository_library_gist(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistRepositoryLibraryImportSummary, String> {
    run_gist(
        app_handle,
        "Gist 仓库清单导入",
        "import-repository-library-gist",
        move |job, token| {
            job.import_repository_library(request, |input| {
                github::fetch_repository_library_gist(token, input)
            })
        },
    )
    .await
}

impl Request<'_> {
    fn verified_account(&self) -> Result<String, String> {
        let account_id = self.user.id.to_string();
        if self.storage.check_github()? != account_id {
            return Err("GitHub 身份已变化，请重新连接账号。".into());
        }
        Ok(account_id)
    }

    fn export_annotation(
        &self,
        transfer: impl FnOnce(&str) -> Result<github::GistExportResult, String>,
    ) -> Result<GistAnnotationExportSummary, String> {
        let account_id = self.verified_account()?;
        (self.emit)(TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "prepare",
            1,
            4,
            "正在读取本地注解快照",
            Some("GitHub Gist".to_owned()),
        ));
        let snapshot = self.storage.export_annotation_snapshot(&account_id)?;
        let tag_count = snapshot.tags.len();
        let repository_count = snapshot.repositories.len();
        let snapshot_json = serde_json::to_string_pretty(&snapshot)
            .map_err(|error| format!("注解快照序列化失败：{error}"))?;
        (self.emit)(TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "save",
            2,
            4,
            format!("正在创建 Gist 备份：{tag_count} 个标签，{repository_count} 条仓库注解"),
            Some("GitHub Gist".to_owned()),
        ));
        self.storage.check_github()?;
        let gist = transfer(&snapshot_json)?;
        self.storage.check_github()?;
        (self.emit)(TaskProgressEvent::succeeded(
            "export-annotation-gist",
            "backup",
            4,
            4,
            format!("注解已导出到 Gist {}", gist.gist_id),
        ));

        Ok(GistAnnotationExportSummary {
            gist_id: gist.gist_id,
            html_url: gist.html_url,
            tag_count,
            repository_count,
        })
    }

    fn import_annotation(
        &self,
        request: ImportAnnotationGistRequest,
        transfer: impl FnOnce(&str) -> Result<String, String>,
    ) -> Result<GistAnnotationImportSummary, String> {
        let gist_id = request.gist_id.trim().to_owned();
        if gist_id.is_empty() {
            return Err("请输入 Gist ID".to_owned());
        }
        let gist_label = format!("Gist {gist_id}");

        let account_id = self.verified_account()?;
        (self.emit)(TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "fetch",
            1,
            4,
            "正在读取 Gist 备份",
            Some(gist_label.clone()),
        ));
        self.storage.check_github()?;
        let snapshot_json = transfer(&gist_id)?;
        self.storage.check_github()?;
        (self.emit)(TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "parse",
            2,
            4,
            "正在解析 Gist 注解快照",
            Some(gist_label.clone()),
        ));
        let snapshot = serde_json::from_str::<storage::AnnotationSnapshot>(&snapshot_json)
            .map_err(|error| format!("注解快照解析失败：{error}"))?;
        (self.emit)(TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "save",
            3,
            4,
            "正在写入本地注解数据库",
            Some(gist_label.clone()),
        ));
        let summary = self
            .storage
            .import_annotation_snapshot(&account_id, &snapshot)?;
        self.storage.check_github()?;
        (self.emit)(TaskProgressEvent::succeeded(
            "import-annotation-gist",
            "backup",
            4,
            4,
            format!(
                "注解已导入：{} 个标签，{} 条仓库注解",
                summary.tag_count, summary.repository_count
            ),
        ));

        Ok(GistAnnotationImportSummary {
            tag_count: summary.tag_count,
            repository_count: summary.repository_count,
            skipped_repository_count: summary.skipped_repository_count,
        })
    }

    fn export_repository_library(
        &self,
        transfer: impl FnOnce(&str) -> Result<github::GistExportResult, String>,
    ) -> Result<GistRepositoryLibraryExportSummary, String> {
        let account_id = self.verified_account()?;
        (self.emit)(TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "prepare",
            1,
            4,
            "正在读取本地仓库清单",
            Some("GitHub Gist".to_owned()),
        ));
        let snapshot = self
            .storage
            .export_repository_library_snapshot(&account_id)?;
        let tag_count = snapshot.tags.len();
        let repository_count = snapshot.repositories.len();
        let snapshot_json = serde_json::to_string_pretty(&snapshot)
            .map_err(|error| format!("仓库快照序列化失败：{error}"))?;
        (self.emit)(TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "save",
            2,
            4,
            format!("正在创建 Gist 备份：{repository_count} 个仓库，{tag_count} 个标签"),
            Some("GitHub Gist".to_owned()),
        ));
        self.storage.check_github()?;
        let gist = transfer(&snapshot_json)?;
        self.storage.check_github()?;
        (self.emit)(TaskProgressEvent::succeeded(
            "export-repository-library-gist",
            "backup",
            4,
            4,
            format!("仓库清单已导出到 Gist {}", gist.gist_id),
        ));

        Ok(GistRepositoryLibraryExportSummary {
            gist_id: gist.gist_id,
            html_url: gist.html_url,
            tag_count,
            repository_count,
        })
    }

    fn import_repository_library(
        &self,
        request: ImportAnnotationGistRequest,
        transfer: impl FnOnce(&str) -> Result<String, String>,
    ) -> Result<GistRepositoryLibraryImportSummary, String> {
        let gist_id = request.gist_id.trim().to_owned();
        if gist_id.is_empty() {
            return Err("请输入 Gist ID".to_owned());
        }
        let gist_label = format!("Gist {gist_id}");

        let account_id = self.verified_account()?;
        (self.emit)(TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "fetch",
            1,
            4,
            "正在读取 Gist 仓库清单",
            Some(gist_label.clone()),
        ));
        self.storage.check_github()?;
        let snapshot_json = transfer(&gist_id)?;
        self.storage.check_github()?;
        (self.emit)(TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "parse",
            2,
            4,
            "正在解析 Gist 仓库快照",
            Some(gist_label.clone()),
        ));
        let snapshot = serde_json::from_str::<storage::RepositoryLibrarySnapshot>(&snapshot_json)
            .map_err(|error| format!("仓库快照解析失败：{error}"))?;
        (self.emit)(TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "save",
            3,
            4,
            "正在写入本地仓库清单",
            Some(gist_label.clone()),
        ));
        let summary = self
            .storage
            .import_repository_library_snapshot(&account_id, &snapshot)?;
        self.storage.check_github()?;
        (self.emit)(TaskProgressEvent::succeeded(
            "import-repository-library-gist",
            "backup",
            4,
            4,
            format!(
                "仓库清单已导入：新增 {} 个，更新 {} 个",
                summary.created_repository_count, summary.updated_repository_count
            ),
        ));

        Ok(GistRepositoryLibraryImportSummary {
            tag_count: summary.tag_count,
            repository_count: summary.repository_count,
            created_repository_count: summary.created_repository_count,
            updated_repository_count: summary.updated_repository_count,
        })
    }
}

#[cfg(test)]
mod tests;
