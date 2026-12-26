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
pub(crate) fn target(link: capture::ExtractedLink) -> Target {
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
        matched: None,
        blocked_reason: link.blocked_reason,
    }
}
pub(super) fn preview(c: &Connection, d: &Draft) -> Result<Vec<Target>, String> {
    let post = origin(d)?;
    let mut links = capture::extract_source_links(&d.body);
    links.retain(|l| {
        post.as_ref()
            .is_none_or(|p| !crate::capture_match::same_link(p, l))
    });
    if d.read_later {
        links.extend(post);
    }
    let account = delivery::connected(c)?;
    let fingerprint = crate::capture_match::origin(&d.source_url, &d.body);
    let mut seen = HashSet::new();
    let mut count = c
        .prepare("SELECT count(*) FROM local_origins WHERE target_id=?1")
        .map_err(failure)?;
    links
        .into_iter()
        .filter_map(|link| {
            let mut t = target(link.clone());
            if !seen.insert(t.id.clone()) {
                return None;
            }
            Some(
                crate::capture_match::classify(
                    c,
                    account.as_deref(),
                    &link,
                    &fingerprint,
                    d.source_id
                        .as_deref()
                        .map(crate::capture_match::Editing::Local),
                )
                .map(|m| {
                    if m.match_state == "blocked" && t.blocked_reason.is_none() {
                        t.blocked_reason = Some("项目身份有冲突，请核对当前地址".into());
                    }
                    t.matched = Some(m);
                    t
                }),
            )
        })
        .map(|target| {
            let mut t = target?;
            t.origins = count.query_row([&t.id], |r| r.get(0)).map_err(failure)?;
            Ok(t)
        })
        .collect()
}
