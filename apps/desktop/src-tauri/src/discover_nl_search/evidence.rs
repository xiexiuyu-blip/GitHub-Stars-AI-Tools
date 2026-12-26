use super::{
    assets::{self, Release},
    conditions::Conditions,
    Check, Project,
};
mod claims;
use base64::{engine::general_purpose::STANDARD, Engine};
use claims::Claim;
use serde_json::Value;

pub fn needs_doc(p: &Conditions) -> bool {
    let h = &p.hard_constraints;
    h.require_gui
        || h.require_offline
        || !h.target_os.is_empty()
        || !h.target_arch.is_empty()
        || !p.exclude_terms.is_empty()
}
pub fn needs_package(p: &Conditions) -> bool {
    let h = &p.hard_constraints;
    h.require_installer || !h.target_os.is_empty() || !h.target_arch.is_empty()
}
fn readme(v: &Value) -> Option<String> {
    if v["encoding"] != "base64" || v["type"] != "file" {
        return None;
    }
    let encoded = v["content"].as_str().filter(|s| s.len() <= 1_400_000)?;
    let bytes = STANDARD.decode(encoded.replace(['\n', '\r'], "")).ok()?;
    let mut body = String::from_utf8(bytes).ok()?;
    body.truncate(body.floor_char_boundary(96_000));
    Some(body)
}
pub fn supplement(
    row: &mut Project,
    plan: &Conditions,
    earlier: bool,
    fetch: &mut dyn FnMut(&str, i64) -> Result<(Value, i64), String>,
) -> Result<(), String> {
    // 用稳定 ID 定位公开搜索命中的仓库，不拼接前端地址。
    let root = format!("/repositories/{}", row.repo_id);
    let mut doc = None;
    let mut package = None;
    if needs_package(plan) {
        let (v, at) = fetch(&format!("{root}/releases/latest"), 3600)?;
        let latest = assets::release(&v);
        let mut older = Vec::new();
        if earlier && latest.is_some() {
            let (list, _) = fetch(&format!("{root}/releases?per_page=8"), 3600)?;
            older = list
                .as_array()
                .into_iter()
                .flatten()
                .take(8)
                .filter_map(assets::release)
                .collect();
        }
        package = Some((latest, older, at));
        check(row, plan, None, package.as_ref());
    }
    if needs_doc(plan) {
        let (v, at) = fetch(&format!("{root}/readme"), 300)?;
        if let Some(text) = readme(&v) {
            doc = Some((text, at))
        }
    }
    check(row, plan, doc.as_ref(), package.as_ref());
    Ok(())
}
type Packages = (Option<Release>, Vec<Release>, i64);
const YES: &str = "satisfied";
const NO: &str = "conflict";
const MAYBE: &str = "unverified";

pub fn check(
    row: &mut Project,
    p: &Conditions,
    doc: Option<&(String, i64)>,
    packages: Option<&Packages>,
) {
    let h = &p.hard_constraints;
    let mut checks = vec![];
    let url = &row.html_url;
    let meta = |key: &str, state: &str, line: String| Check {
        key: key.into(),
        state: state.into(),
        line,
        href: url.clone(),
        checked_at: row.fetched_at,
        os: None,
        arch: None,
        tag: None,
    };
    if let Some(after) = &p.pushed_after {
        let date = row.pushed_at.as_deref().and_then(|v| v.get(..10));
        checks.push(meta(
            "pushed_after",
            match date {
                Some(d) if d >= after.as_str() => YES,
                Some(_) => NO,
                None => MAYBE,
            },
            format!("最近代码推送：{}", date.unwrap_or("时间未知")),
        ))
    }
    if !h.license_allow.is_empty() {
        let value = row.license.as_deref();
        let matched =
            value.is_some_and(|v| h.license_allow.iter().any(|x| v.eq_ignore_ascii_case(x)));
        checks.push(meta(
            "license_allow",
            if matched {
                YES
            } else if value.is_some() {
                NO
            } else {
                MAYBE
            },
            format!("开源协议：{}", value.unwrap_or("未注明")),
        ))
    }
    let (latest, older, at) = packages
        .map(|(l, o, t)| (l.as_ref(), o.as_slice(), *t))
        .unwrap_or((None, &[], row.fetched_at));
    let mut proof = assets::verdict(h, latest, older);
    if packages.is_some() && latest.is_none() {
        proof.text = "未查到可核实的正式版附件，请到发布页确认。".into()
    }
    let package = |key: &str| Check {
        key: key.into(),
        state: if proof.kind == "unverified" {
            MAYBE
        } else {
            YES
        }
        .into(),
        line: proof.text.clone(),
        checked_at: at,
        href: if proof.tag.is_empty() {
            format!("{url}/releases")
        } else {
            format!(
                "{url}/releases/tag/{}",
                url::form_urlencoded::byte_serialize(proof.tag.as_bytes()).collect::<String>()
            )
        },
        tag: (!proof.tag.is_empty()).then(|| proof.tag.clone()),
        os: proof.os.clone(),
        arch: proof.arch.clone(),
    };
    if h.require_installer {
        checks.push(package("require_installer"))
    }
    let clauses = claims::sources(row, doc);
    let quote = |key: &str, claim, unknown: &str| claims::check(row, &clauses, key, claim, unknown);
    for (key, targets) in [("target_os", &h.target_os), ("target_arch", &h.target_arch)] {
        for v in targets {
            let k = format!("{key}:{v}");
            let mut found = package(&k);
            let right = if key == "target_os" {
                proof.os.as_deref() == Some(v)
            } else {
                proof
                    .arch
                    .as_deref()
                    .is_some_and(|a| a == v || a == "universal")
            };
            let hit = quote(&k, Claim::Target(v), &format!("尚未核实是否支持 {v}"));
            if !right {
                if hit.state != MAYBE || !h.require_installer || hit.href.ends_with("#readme") {
                    found = hit;
                } else {
                    found.state = MAYBE.into();
                }
            } else if hit.state == NO {
                found.state = MAYBE.into();
                found.line = format!("附件与公开说明不一致，请确认。{} {}", found.line, hit.line);
            }
            checks.push(found);
        }
    }
    if h.require_offline {
        checks.push(quote(
            "require_offline",
            Claim::Offline,
            "项目说明未明确说明是否支持完全离线运行",
        ))
    }
    if h.require_gui {
        checks.push(quote("require_gui", Claim::Gui, "尚未核实图形界面"))
    }
    for term in &p.exclude_terms {
        checks.push(quote(
            &format!("exclude:{term}"),
            Claim::Exclude(term),
            &format!("尚未核实能否排除「{term}」"),
        ));
    }
    row.checks = checks;
}
