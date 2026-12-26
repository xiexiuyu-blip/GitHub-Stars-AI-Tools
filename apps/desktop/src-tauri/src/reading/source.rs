use super::{
    digest, media,
    network::{header, Failure, Github, PublicApi},
    now,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Mutex},
};

pub(crate) const PRIVATE:&str="未能确认该项目为公开 GitHub 内容，为保护隐私未向外部 AI 发送原文，仅可查看你有权访问的本机内容。";
pub(crate) const EXPIRED: &str = "项目或账号已变化，请重新打开项目说明。";
pub(crate) const MAX_SOURCE: usize = 1_000_000;
const MAX_LIVE: usize = 48;
static LIVE: Mutex<VecDeque<Arc<Document>>> = Mutex::new(VecDeque::new());

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SourceRef {
    pub full_name: String,
    pub repo_id: Option<String>,
    #[serde(default)]
    pub description_only: bool,
    #[serde(default)]
    pub cached_only: bool,
    #[serde(default)]
    pub active_only: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    pub repo_id: String,
    pub full_name: String,
    pub source_kind: String,
    pub source_path: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub revision: String,
    pub original_markdown: String,
    pub fetched_at: i64,
    pub etag: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Document {
    pub document_id: String,
    #[serde(flatten)]
    pub source: Snapshot,
    pub offline: bool,
    pub library_id: Option<String>,
    pub images: Vec<media::ImageRef>,
    #[serde(skip)]
    pub generation: u64,
    #[serde(skip)]
    pub owner: Option<String>,
    #[serde(skip)]
    pub database: std::path::PathBuf,
    #[serde(skip)]
    pub layout: super::segments::Layout,
}
pub(crate) fn valid_name(name: &str) -> bool {
    let Some((owner, repo)) = name.split_once('/') else {
        return false;
    };
    !owner.is_empty()
        && owner.len() <= 39
        && !repo.is_empty()
        && repo.len() <= 100
        && !matches!(repo, "." | "..")
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn valid_path(path: &str) -> bool {
    path.len() <= 480
        && !path.contains(['\\', ':', '?', '#', '%'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
pub(crate) fn public_repo(value: &Value) -> Option<(String, String)> {
    let id = value["id"].as_u64().filter(|id| *id > 0)?;
    let name = value["full_name"].as_str().filter(|s| valid_name(s))?;
    (value["private"] == false && value["visibility"] == "public" && value["disabled"] != true)
        .then(|| (id.to_string(), name.into()))
}
impl SourceRef {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_name(&self.full_name)
            || self.repo_id.as_ref().is_some_and(|id| {
                !id.parse::<u64>()
                    .is_ok_and(|n| n > 0 && n.to_string() == *id)
            })
        {
            return Err(PRIVATE.into());
        }
        Ok(())
    }
    pub(crate) fn matches(&self, id: &str, name: &str) -> bool {
        match self.repo_id.as_deref() {
            Some(known) if !id.is_empty() => id == known,
            _ => name.eq_ignore_ascii_case(&self.full_name),
        }
    }
    pub fn kind(&self) -> &'static str {
        if self.description_only {
            "description"
        } else {
            "readme"
        }
    }
}
impl Snapshot {
    pub fn reference(&self) -> SourceRef {
        SourceRef {
            full_name: self.full_name.clone(),
            repo_id: Some(self.repo_id.clone()),
            description_only: self.source_kind == "description",
            cached_only: false,
            active_only: false,
        }
    }
    fn version(&self) -> String {
        digest(format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            self.repo_id,
            self.full_name,
            self.source_kind,
            self.git_ref,
            self.source_path,
            self.original_markdown
        ))
    }
    pub fn valid(&self) -> bool {
        self.reference().validate().is_ok()
            && self.original_markdown.len() <= MAX_SOURCE
            && self.revision == self.version()
            && valid_path(&self.git_ref)
            && match self.source_kind.as_str() {
                "description" => {
                    self.source_path == "description"
                        && self.original_markdown.chars().count() <= 400
                }
                "readme" => valid_path(&self.source_path),
                _ => false,
            }
    }
}

pub(crate) fn verify(
    api: &dyn PublicApi,
    reference: &SourceRef,
    old: Option<&Snapshot>,
) -> Result<Snapshot, Failure> {
    reference.validate().map_err(|_| Failure::Invalid)?;
    let root = format!("/repos/{}", reference.full_name);
    let info = api.fetch(&root, None)?;
    if matches!(info.status, 404 | 410) {
        return Err(Failure::Revoked);
    }
    if info.status != 200 {
        return Err(Failure::Invalid);
    }
    let json: Value = serde_json::from_str(&info.body).map_err(|_| Failure::Invalid)?;
    if json["private"] == true
        || matches!(json["visibility"].as_str(), Some("private" | "internal"))
        || json["disabled"] == true
    {
        return Err(Failure::Revoked);
    }
    // 不完整的回包只能停止本次请求，不能据此撤销上次核实的公开身份。
    let (repo_id, name) = public_repo(&json).ok_or(Failure::Invalid)?;
    if !name.eq_ignore_ascii_case(&reference.full_name)
        || reference
            .repo_id
            .as_deref()
            .or_else(|| old.map(|s| s.repo_id.as_str()))
            .is_some_and(|known| known != repo_id)
    {
        return Err(Failure::Revoked);
    }
    let branch = json["default_branch"]
        .as_str()
        .filter(|s| valid_path(s) && *s != "HEAD")
        .ok_or(Failure::Invalid)?;
    let mut snapshot = Snapshot {
        full_name: name,
        repo_id,
        source_path: "description".into(),
        source_kind: reference.kind().into(),
        revision: String::new(),
        git_ref: branch.into(),
        original_markdown: String::new(),
        fetched_at: now(),
        etag: None,
    };
    if reference.description_only {
        if json
            .get("description")
            .is_some_and(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()))
        {
            return Err(Failure::Missing);
        }
        snapshot.original_markdown = json["description"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.chars().count() <= 400)
            .ok_or(Failure::Invalid)?
            .into();
    } else {
        let known = old.filter(|old| {
            old.repo_id == snapshot.repo_id
                && old.full_name == snapshot.full_name
                && old.git_ref == branch
                && old.source_kind == "readme"
                && old.valid()
        });
        let previous = known.and_then(|s| s.etag.as_deref());
        let path = format!("{root}/readme?ref={}", crate::web_fetch::url_encode(branch));
        let res = api.fetch(&path, previous)?;
        if res.status == 304 && previous.is_some() {
            let mut cached = known.ok_or(Failure::Invalid)?.clone();
            cached.fetched_at = now();
            return Ok(cached);
        }
        if matches!(res.status, 404 | 410) {
            return Err(Failure::Missing);
        }
        if res.status != 200 {
            return Err(Failure::Invalid);
        }
        let data: Value = serde_json::from_str(&res.body).map_err(|_| Failure::Invalid)?;
        let path = data["path"]
            .as_str()
            .filter(|s| valid_path(s))
            .ok_or(Failure::Invalid)?;
        let sha = data["sha"].as_str().ok_or(Failure::Invalid)?;
        if !path
            .rsplit('/')
            .next()
            .is_some_and(|file| file.to_ascii_lowercase().starts_with("readme"))
            || data["encoding"] != "base64"
            || sha.len() != 40
            || !sha.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(Failure::Invalid);
        }
        let encoded = data["content"]
            .as_str()
            .filter(|s| s.len() <= 1_500_000)
            .ok_or(Failure::Invalid)?;
        let bytes = STANDARD
            .decode(encoded.replace(['\r', '\n'], ""))
            .map_err(|_| Failure::Invalid)?;
        if bytes.is_empty() || bytes.len() > MAX_SOURCE {
            return Err(Failure::Invalid);
        }
        snapshot.source_path = path.into();
        snapshot.original_markdown = String::from_utf8(bytes).map_err(|_| Failure::Invalid)?;
        snapshot.etag = header(&res, "etag")
            .filter(|v| v.len() <= 180)
            .map(str::to_owned);
    }
    snapshot.revision = snapshot.version();
    Ok(snapshot)
}

pub(crate) fn register(
    path: &Path,
    source: Snapshot,
    offline: bool,
    generation: u64,
    flight: &super::cache::revoke::Flight,
) -> Result<Arc<Document>, String> {
    if !source.valid() || generation != super::generation() {
        return Err(EXPIRED.into());
    }
    let owner = super::account(path)?;
    let library_id = if let Some(id) = &owner {
        crate::v2_ops::open_db(path)?.query_row("SELECT id FROM repositories WHERE account_id=?1 AND id=?2 AND full_name=?3 COLLATE NOCASE AND sync_status='active'",
            rusqlite::params![id,format!("{}:{}",id,source.repo_id),source.full_name],|r|r.get(0)).optional().map_err(|_|EXPIRED)?
    } else {
        None
    };
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| EXPIRED)?;
    let document_id = digest(bytes);
    let images = media::images(&source);
    let doc = Arc::new(Document {
        document_id,
        database: path.to_owned(),
        layout: super::segments::parse(&source),
        owner,
        generation,
        images,
        source,
        library_id,
        offline,
    });
    let mut active = LIVE.lock().map_err(|_| EXPIRED)?;
    flight.check_project(&doc.source.full_name, Some(&doc.source.repo_id))?;
    if generation != super::generation() {
        return Err(EXPIRED.into());
    }
    active.retain(|other| {
        other.database != path
            || other.source.repo_id != doc.source.repo_id
            || other.source.source_kind != doc.source.source_kind
            || other.source.revision == doc.source.revision
    });
    if active.len() >= MAX_LIVE {
        active.pop_front();
    }
    active.push_back(doc.clone());
    Ok(doc)
}

pub(crate) fn require(path: &Path, id: &str, revision: &str) -> Result<Arc<Document>, String> {
    let doc = LIVE
        .lock()
        .map_err(|_| EXPIRED)?
        .iter()
        .find(|d| {
            d.database == path
                && d.document_id == id
                && d.source.revision == revision
                && d.generation == super::generation()
        })
        .cloned()
        .ok_or(EXPIRED)?;
    if super::account(path)? != doc.owner {
        return Err(EXPIRED.into());
    }
    super::cache::current(&crate::v2_ops::open_db(path)?, &doc.source)?;
    Ok(doc)
}
pub(super) fn active(doc: &Document) -> bool {
    LIVE.lock()
        .is_ok_and(|docs| docs.iter().any(|v| v.document_id == doc.document_id))
}
pub(super) fn retire(path: &Path, r: &SourceRef, whole: bool) -> Result<(), String> {
    LIVE.lock().map_err(|_| EXPIRED)?.retain(|doc| {
        doc.database != path
            || (!whole && doc.source.source_kind != r.kind())
            || !r.matches(&doc.source.repo_id, &doc.source.full_name)
    });
    Ok(())
}
pub(crate) fn forget(path: &Path) {
    if let Ok(mut docs) = LIVE.lock() {
        docs.retain(|d| d.database != path);
    }
}
pub(crate) fn reset() {
    if let Ok(mut docs) = LIVE.lock() {
        docs.clear();
    }
}
pub(crate) fn open(path: &Path, reference: &SourceRef) -> Result<Arc<Document>, String> {
    reference.validate()?;
    let generation = super::generation();
    if reference.active_only {
        let doc = LIVE
            .lock()
            .map_err(|_| EXPIRED)?
            .iter()
            .rev()
            .find(|d| {
                d.database == path
                    && !d.offline
                    && reference.matches(&d.source.repo_id, &d.source.full_name)
                    && d.generation == generation
                    && d.source
                        .full_name
                        .eq_ignore_ascii_case(&reference.full_name)
                    && d.source.source_kind == reference.kind()
            })
            .cloned()
            .ok_or(EXPIRED)?;
        return require(path, &doc.document_id, &doc.source.revision);
    }
    if reference.cached_only {
        return super::cache::load(path, reference, None, generation);
    }
    super::cache::load(path, reference, Some(&Github::current(path)?), generation)
}

#[cfg(test)]
pub(crate) mod tests;
