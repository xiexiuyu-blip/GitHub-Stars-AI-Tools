//! 一轮检查只有一个持有网络预算的工作任务。前台取一次结果，主窗口至多另收一次已核实的更高补丁。
use super::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock,
    },
};
use tauri::Emitter;
use tokio::sync::oneshot;

#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Selection {
    pub(super) id: u64,
    pub(super) pick: Option<Pick>,
    pub(super) partial: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Stage {
    Started,
    Fallback,
    Patch(Pick),
}

#[derive(Default, Clone)]
pub(super) struct Series(Arc<AtomicU64>);
pub(super) static ROUNDS: LazyLock<Series> = LazyLock::new(Series::default);

type Emit = Box<dyn Fn(u64, Stage) + Send + Sync>;

#[derive(Default)]
pub(super) struct Reporter {
    id: u64,
    series: Series,
    send: Option<oneshot::Sender<NoticeResult<Selection>>>,
    emit: Option<Emit>,
    shown: Option<Pick>,
}

impl Reporter {
    fn signal(&self, stage: Stage) {
        if self.series.0.load(Ordering::SeqCst) == self.id {
            if let Some(emit) = &self.emit {
                emit(self.id, stage);
            }
        }
    }
    pub(super) fn fallback(&self) {
        self.signal(Stage::Fallback)
    }
    pub(super) fn partial(&mut self, pick: &Pick) {
        if let Some(tx) = self.send.take() {
            self.shown = Some(pick.clone());
            let _ = tx.send(Ok(Selection {
                id: self.id,
                pick: Some(pick.clone()),
                partial: true,
            }));
        }
    }
    fn finish(mut self, result: NoticeResult<Option<Pick>>) {
        if let Some(tx) = self.send.take() {
            let _ = tx.send(result.map(|pick| Selection {
                id: self.id,
                pick,
                partial: false,
            }));
        } else if let (Some(previous), Ok(Some(pick))) = (&self.shown, result) {
            if stable(&pick.tag).and_then(version) > stable(&previous.tag).and_then(version) {
                self.signal(Stage::Patch(pick));
            }
        }
    }
}

impl Series {
    pub(super) async fn start<F, T>(
        &self,
        path: PathBuf,
        platform: &'static str,
        get: F,
        emit: impl Fn(u64, Stage) + Send + Sync + 'static,
    ) -> NoticeResult<Selection>
    where
        F: Fn(Query) -> T + Send + Sync + 'static,
        T: Future<Output = NoticeResult<Reply>> + Send + 'static,
    {
        let id = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        let (send, receive) = oneshot::channel();
        let mut reporter = Reporter {
            id,
            series: self.clone(),
            send: Some(send),
            emit: Some(Box::new(emit)),
            shown: None,
        };
        reporter.signal(Stage::Started);
        tokio::spawn(async move {
            let result = pages::scan(&path, platform, get, &mut reporter).await;
            reporter.finish(result);
        });
        receive.await.map_err(|_| ERROR)?
    }
}

pub(super) fn to_main(app: tauri::AppHandle, current: String) -> impl Fn(u64, Stage) + Send + Sync {
    use serde_json::json;
    move |id, stage| {
        let payload = match stage {
            Stage::Started => json!({"checkId":id,"started":true}),
            Stage::Fallback => json!({"checkId":id,"fallbackActive":true}),
            Stage::Patch(pick) => {
                let base = Notice {
                    check_id: Some(id),
                    partial: None,
                    status: Status::Configured,
                    current_version: current.clone(),
                    architecture: std::env::consts::ARCH.into(),
                    source_key: Some("github-releases-v1".into()),
                    release: None,
                };
                let Ok(reply) = resolved(base, Some(pick)) else {
                    return;
                };
                if !matches!(reply.status, Status::Available) {
                    return;
                }
                json!({"checkId":id,"update":reply})
            }
        };
        let _ = app.emit_to("main", "trial-notice-progress", payload);
    }
}
