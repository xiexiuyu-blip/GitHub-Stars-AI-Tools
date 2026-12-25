use super::*;
pub(super) fn origin(d: &Draft) -> Result<Option<capture::ExtractedLink>, String> {
    if d.body.len() > 128 * 1024
        || d.note.len() > 4096
        || d.title.len() > 512
        || d.channel.len() > 256
        || d.source_url.len() > 2048
        || d.selected.len() > 200
    {
        return Err("内容过长，请分段收集。".into());
    }
    if d.source_url.is_empty() {
        return Ok(None);
    }
    capture::source_url_link(&d.source_url)
        .filter(|l| l.blocked_reason.is_none())
        .map(Some)
        .ok_or_else(|| "请填写可用的原帖链接。".into())
}
pub(super) fn target(link: capture::ExtractedLink) -> Target {
    let url = link.normalized_url;
    let mut label = url.trim_start_matches("https://").to_string();
    let kind = match link.kind.as_str() {
        "github_repo" => {
            label = label.trim_start_matches("github.com/").into();
            "项目"
        }
        "github_skill" => {
            // raw、blob、tree 三种写法以项目和相对目录识别同一 Skill。
            let parts: Vec<_> = label.split('/').collect();
            let start = if parts.first() == Some(&"raw.githubusercontent.com") {
                4
            } else {
                5
            };
            let mut path = parts.get(start..).unwrap_or_default().join("/");
            if path.to_ascii_lowercase().ends_with("skill.md") {
                path.truncate(path.len() - 8);
            }
            path = path.trim_end_matches('/').into();
            let repo = parts.get(1..3).unwrap_or_default().join("/");
            label = format!("{repo}/{path}");
            "Skill"
        }
        _ => "教程",
    }
    .to_owned();
    let key = if kind == "Skill" { &label } else { &url };
    let id = digest(format!("{kind}\n{key}").as_bytes());
    Target {
        id,
        kind,
        url,
        label,
        origins: 0,
        repository_id: None,
    }
}
pub(super) fn preview(c: &Connection, d: &Draft) -> Result<Vec<Target>, String> {
    let post = origin(d)?;
    let mut links = capture::extract_source_links(&d.body);
    links.retain(|l| {
        l.blocked_reason.is_none()
            && post
                .as_ref()
                .is_none_or(|p| p.normalized_url != l.normalized_url)
    });
    if d.read_later {
        links.extend(post);
    }
    let mut seen = HashSet::new();
    let mut count = c
        .prepare("SELECT count(*) FROM local_origins WHERE target_id=?1")
        .map_err(failure)?;
    links
        .into_iter()
        .map(target)
        .filter(|t| seen.insert(t.id.clone()))
        .map(|mut t| {
            t.origins = count.query_row([&t.id], |r| r.get(0)).map_err(failure)?;
            Ok(t)
        })
        .collect()
}
