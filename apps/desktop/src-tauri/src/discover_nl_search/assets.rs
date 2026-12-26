//! 文件名只能证明发行版提供了哪种包，不能证明安装、授权或界面。
use super::conditions::Hard;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize)]
pub(super) struct Asset {
    kind: &'static str,
    os: Option<&'static str>,
    arch: Option<&'static str>,
}
fn classify(raw: &str) -> Asset {
    let n = raw.to_ascii_lowercase();
    let ext = n.rsplit('.').next().unwrap_or("");
    let tokens = n
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    let has = |names: &[&str]| tokens.iter().any(|v| names.contains(v));
    let aux = |kind| Asset {
        kind,
        os: None,
        arch: None,
    };
    match ext {
        "sha256" | "sha512" | "md5" | "asc" | "sig" => return aux("checksum_or_sig"),
        "blockmap" | "json" | "yml" | "yaml" | "releases" => return aux("updater_metadata"),
        "pdb" | "dsym" | "debug" => return aux("debug_or_metadata"),
        "bin" | "safetensors" | "gguf" | "onnx" => return aux("model_data"),
        "whl" | "vsix" | "jar" | "dll" | "so" => return aux("plugin_or_library"),
        _ => {}
    }
    if has(&["sha256sums", "sha512sums", "checksums"]) {
        return aux("checksum_or_sig");
    }
    if has(&["src", "source", "sources"]) {
        return aux("source_only");
    }
    if n.contains(".7z.") || has(&["weights", "dataset"]) {
        return aux("model_data");
    }
    let explicit = if has(&["darwin", "macos", "osx", "mac"]) {
        Some("macos")
    } else if has(&["win", "win32", "win64", "windows"]) {
        Some("windows")
    } else if has(&["android"]) {
        Some("android")
    } else if has(&["linux", "ubuntu", "debian", "fedora"]) {
        Some("linux")
    } else {
        None
    };
    let format = match ext {
        "exe" | "msi" => Some("windows"),
        "dmg" | "pkg" => Some("macos"),
        "appimage" | "deb" | "rpm" => Some("linux"),
        "apk" => Some("android"),
        _ => None,
    };
    if format.is_some() && explicit.is_some() && format != explicit {
        return aux("unknown");
    }
    let os = format.or(explicit);
    let arch = if has(&["universal", "universal2"]) {
        Some("universal")
    } else if has(&["arm64", "aarch64"]) {
        Some("arm64")
    } else if has(&["x64", "amd64", "win64"]) || tokens.windows(2).any(|t| t == ["x86", "64"]) {
        Some("x64")
    } else if has(&["x86", "i386", "i686", "win32"]) {
        Some("x86")
    }
    // 约定的单文件发行名，不向其它裸 exe 推断架构。
    else if n == "yt-dlp.exe" {
        Some("x64")
    } else if n == "yt-dlp_macos" {
        Some("universal")
    } else {
        None
    };
    let kind = match ext {
        "exe" if has(&["installer", "setup", "install"]) => "installer",
        "msi" | "dmg" | "pkg" | "deb" | "rpm" | "apk" => "installer",
        "exe" | "zip" | "7z" | "tgz" | "appimage" => "portable",
        _ if n.ends_with(".tar.gz") || n.ends_with(".tar.xz") || n == "yt-dlp_macos" => "portable",
        _ => return aux("unknown"),
    };
    Asset { kind, os, arch }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Release {
    pub tag_name: String,
    pub prerelease: bool,
    pub published_at: String,
    pub assets: Vec<String>,
}
pub(super) fn release(v: &Value) -> Option<Release> {
    if v["draft"] != false {
        return None;
    }
    let tag = v["tag_name"].as_str()?;
    if tag.len() > 128 || tag.is_empty() || tag.chars().any(char::is_control) {
        return None;
    }
    let assets = v["assets"]
        .as_array()?
        .iter()
        .take(256)
        .filter(|v| v["state"] == "uploaded" && v["size"].as_u64().is_some_and(|n| n > 0))
        .filter_map(|v| v["name"].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 255 && !s.chars().any(char::is_control))
        .map(String::from)
        .collect();
    let published_at = v["published_at"].as_str()?;
    time::OffsetDateTime::parse(published_at, &time::format_description::well_known::Rfc3339)
        .ok()?;
    Some(Release {
        tag_name: tag.into(),
        prerelease: v["prerelease"].as_bool()?,
        published_at: published_at.into(),
        assets,
    })
}
fn platform(key: &str) -> &str {
    match key {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        "android" => "Android",
        _ => key,
    }
}
pub(super) struct Verdict {
    pub kind: &'static str,
    pub text: String,
    pub tag: String,
    pub os: Option<String>,
    pub arch: Option<String>,
}
fn select<'a>(r: &'a Release, h: &Hard) -> Option<(&'a str, Asset)> {
    if r.prerelease {
        return None;
    }
    r.assets
        .iter()
        .map(|name| (name.as_str(), classify(name)))
        .filter(|(_, a)| {
            a.os.is_some_and(|os| h.target_os.is_empty() || h.target_os.iter().any(|v| v == os))
                && (h.target_arch.is_empty()
                    || a.arch.is_some_and(|arch| {
                        arch == "universal" || h.target_arch.iter().any(|v| v == arch)
                    }))
                && (a.arch.is_some()
                    || a.kind == "installer"
                    || a.kind == "portable" && a.os.is_some() && h.target_arch.is_empty())
        })
        .max_by_key(|(_, a)| a.kind == "installer")
}
pub(super) fn verdict(h: &Hard, latest: Option<&Release>, older: &[Release]) -> Verdict {
    let unknown = |text, tag| Verdict {
        kind: "unverified",
        text,
        tag,
        os: None,
        arch: None,
    };
    let Some(r) = latest.filter(|v| !v.prerelease) else {
        return unknown(
            "为节省 GitHub 接口配额未自动批量查附件".into(),
            String::new(),
        );
    };
    let tag = &r.tag_name;
    for entry in std::iter::once(r).chain(
        older
            .iter()
            .filter(|v| v.published_at < r.published_at && v.tag_name != *tag),
    ) {
        let Some((name, a)) = select(entry, h) else {
            continue;
        };
        let os = platform(a.os.unwrap_or(""));
        let target = if name.eq_ignore_ascii_case("yt-dlp.exe") {
            os.into()
        } else {
            format!("{} {}", os, a.arch.unwrap_or(""))
                .trim()
                .to_string()
        };
        let form = if a.kind == "installer" {
            "安装器"
        } else if name.to_ascii_lowercase().ends_with(".exe") {
            "便携可执行文件"
        } else {
            "便携压缩包"
        };
        let (kind, text) = if entry.tag_name == *tag {
            (
                "satisfied",
                format!("发行版 {tag} 含 {target} {form}：{name}"),
            )
        } else {
            (
                "satisfied_older_release",
                format!(
                    "最新正式版 {tag} 未见该平台包；较早正式版 {} 提供：{name}",
                    entry.tag_name
                ),
            )
        };
        return Verdict {
            kind,
            text,
            tag: entry.tag_name.clone(),
            os: a.os.map(String::from),
            arch: a.arch.map(String::from),
        };
    }
    let files = r.assets.iter().map(|n| classify(n)).collect::<Vec<_>>();
    let has = |kind| files.iter().any(|a| a.kind == kind);
    let other = files.iter().filter(|a| a.os.is_some()).collect::<Vec<_>>();
    let reason = if let Some(a) = other.first() {
        let os = a.os.unwrap_or("");
        if other.iter().any(|b| b.os != a.os) {
            "未见该系统和架构的可用安装包".to_string()
        } else if other.len() == 1
            && (!h.target_arch.is_empty()
                && a.arch.is_some()
                && (h.target_os.iter().any(|v| v == os) || os == "macos"))
        {
            format!(
                "仅有其他系统或架构附件（{} {}）",
                platform(os),
                a.arch.unwrap_or("")
            )
        } else {
            format!("仅有其他系统附件（{}）", platform(os))
        }
    } else if files.is_empty() || files.iter().all(|a| a.kind == "source_only") {
        if let Some(pre) = older.iter().find(|v| v.prerelease) {
            format!("仅含源码包，预发布版 {} 不可冒充正式版安装包", pre.tag_name)
        } else {
            return unknown(
                "最新发行版仅含源码包（Source code），未见预编译安装包".into(),
                tag.clone(),
            );
        }
    } else if files.iter().all(|a| a.kind == "updater_metadata") {
        "仅含更新器差分清单，未见预编译安装包".into()
    } else if has("debug_or_metadata") {
        "仅含校验、签名或调试文件，未见预编译安装包".into()
    } else if has("checksum_or_sig") {
        "仅含签名或更新清单，未见用户可直接安装的包".into()
    } else if has("plugin_or_library") {
        "仅含开发库或编辑器扩展包，未见独立桌面安装包".into()
    } else if has("model_data") {
        "仅含模型权重或数据分卷，未见预编译安装包".into()
    } else {
        "未见可确认的安装包".into()
    };
    unknown(format!("最新正式版 {tag} {reason}"), tag.clone())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_assets_twenty_exact_public_cases() {
        let suite: Value = serde_json::from_str(include_str!("assets/golden.json")).unwrap();
        let cases = suite["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 20);
        for c in cases {
            let query = &c["query_constraints"];
            let h = Hard {
                target_os: vec![query["target_os"].as_str().unwrap().into()],
                target_arch: query["target_arch"]
                    .as_str()
                    .map(|s| vec![s.into()])
                    .unwrap_or_default(),
                require_installer: true,
                ..Default::default()
            };
            let latest: Option<Release> =
                serde_json::from_value(c["latest_release"].clone()).unwrap();
            let older: Vec<Release> = c
                .get("older_releases")
                .map(|v| serde_json::from_value(v.clone()).unwrap())
                .unwrap_or_default();
            for (name, proof) in c["expected_asset_classifications"].as_object().unwrap() {
                assert_eq!(
                    serde_json::to_value(classify(name)).unwrap(),
                    *proof,
                    "{name}"
                );
            }
            let actual = verdict(&h, latest.as_ref(), &older);
            if let Some(first) = c.get("expected_verdict_latest_only") {
                assert_eq!(*first, verdict(&h, latest.as_ref(), &[]).kind)
            }
            assert_eq!(c["expected_verdict"], actual.kind, "{}", c["id"]);
            assert_eq!(c["expected_evidence_line"], actual.text, "{}", c["id"]);
            assert_eq!(
                c["expected_badge"],
                if actual.kind == "unverified" {
                    "待确认"
                } else {
                    "已核实依据"
                }
            );
            eprintln!("{} {} {}", c["id"], actual.kind, actual.text);
        }
        assert!(classify("unknown.exe").arch.is_none());
        assert_eq!(classify("x-apple-darwin-x64-setup.exe").kind, "unknown");
    }
}
