use super::{
    assets::{self, Release},
    conditions::Conditions,
    Check, Project,
};
use base64::{engine::general_purpose::STANDARD, Engine};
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
    let mut sources = vec![(
        row.description.as_deref().unwrap_or(""),
        false,
        row.fetched_at,
    )];
    if let Some((d, at)) = doc {
        sources.extend(
            d.lines()
                .take(2400)
                .filter(|v| v.len() < 1600)
                .map(|v| (v, true, *at)),
        )
    }
    let words = sources
        .into_iter()
        .map(|(v, d, t)| (v, v.to_ascii_lowercase(), d, t))
        .collect::<Vec<_>>();
    let quote = |key: &str, positive: &[&str], negative: &[&str], unknown: &str| {
        for (phrases, state) in [(negative, NO), (positive, YES)] {
            for (raw, line, readme, t) in &words {
                if let Some(index) = phrases.iter().filter_map(|v| line.find(v)).min() {
                    let start = raw.ceil_char_boundary(index.saturating_sub(55));
                    let text = raw[start..].chars().take(135).collect::<String>();
                    let mut c = meta(
                        key,
                        state,
                        format!(
                            "{}提及：「{}」",
                            if *readme {
                                "项目说明"
                            } else {
                                "项目简介"
                            },
                            text.trim()
                        ),
                    );
                    if *readme {
                        c.href = format!("{url}#readme")
                    }
                    c.checked_at = *t;
                    return c;
                }
            }
        }
        meta(key, MAYBE, unknown.into())
    };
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
            if !right {
                let options: &[&str] = match v.as_str() {
                    "macos" => &["macos", "mac os x"],
                    "x64" => &["x64", "amd64", "x86_64"],
                    "arm64" => &["arm64", "aarch64"],
                    _ => &[v],
                };
                let hit = quote(
                    &k,
                    options,
                    &[
                        &format!("no {v} support"),
                        &format!("does not support {v}"),
                        &format!("{v} is not supported"),
                    ],
                    &format!("尚未核实是否支持 {v}"),
                );
                if hit.state != MAYBE || !h.require_installer {
                    found = hit
                } else {
                    found.state = MAYBE.into()
                }
            }
            checks.push(found);
        }
    }
    let cloud = [
        "cloud only",
        "cloud-only",
        "paid api only",
        "requires internet",
        "no offline",
        "not offline",
        "does not work offline",
        "仅云端",
        "需要联网",
        "不支持离线",
    ];
    let cli = [
        "cli only",
        "cli-only",
        "command-line only",
        "no gui",
        "without a gui",
        "仅命令行",
        "纯命令行",
        "无图形界面",
    ];
    if h.require_offline {
        checks.push(quote(
            "require_offline",
            &[
                "works offline",
                "runs offline",
                "fully offline",
                "offline mode",
                "offline-first",
                "无需联网",
                "离线运行",
                "完全离线",
            ],
            &cloud,
            "项目说明未明确说明是否支持完全离线运行",
        ))
    }
    if h.require_gui {
        checks.push(quote(
            "require_gui",
            &[
                "graphical user interface",
                " gui",
                "desktop app",
                "图形界面",
                "桌面应用",
            ],
            &cli,
            "尚未核实图形界面",
        ))
    }
    for term in &p.exclude_terms {
        let (yes, no): (&[&str], &[&str]) = match term.as_str() {
            "cli-only" => (&[" gui", "graphical user interface", "图形界面"], &cli),
            "cloud-paid-only" => (
                &["fully offline", "works offline", "完全离线", "runs offline"],
                &cloud,
            ),
            "api-only" => (
                &["desktop app", " gui", "图形界面"],
                &["api only", "api-only", "纯接口", "仅提供接口"],
            ),
            "awesome-list" => (&[], &["awesome list", "awesome-"]),
            _ => (&[], &[term.as_str()]),
        };
        let mut item = quote(&format!("exclude:{term}"), yes, no, "未发现排除词");
        if item.state == MAYBE && yes.is_empty() {
            item.state = YES.into();
            item.line = format!("已查公开字段未发现「{term}」")
        }
        checks.push(item)
    }
    row.checks = checks;
}
