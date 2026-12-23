use super::{
    contains_word, mentions_release, web_only, ForeignOs, TaskKind, SOURCE_COMMANDS,
    WINDOWS_MARKERS,
};
use crate::desktop_host::Host;

pub(super) fn windows() -> bool {
    Host::current() == Host::Windows
}

const MAC_INSTALL: &[&str] = &[
    ".dmg",
    ".pkg",
    ".app",
    "brew install",
    "homebrew",
    "macos",
    "mac os",
];

pub(super) fn install_base(form: &str, how: &str) -> Option<&'static str> {
    if !windows() || !matches!(form, "app" | "cli") || contains_word(how, "docker") || web_only(how)
    {
        return None;
    }
    if WINDOWS_MARKERS.iter().any(|m| how.contains(m)) {
        return Some("按项目正式发行页提供的 Windows 安装说明操作；先核对来源和架构，要管理员权限或系统阻止运行时先告诉我");
    }
    if MAC_INSTALL.iter().any(|m| how.contains(m)) {
        return Some(
            "装法提到了 macOS：请先查项目是否另有 Windows x64 的安装说明，不要按 Mac 步骤操作",
        );
    }
    if form == "app" && mentions_release(how) && !SOURCE_COMMANDS.iter().any(|m| how.contains(m)) {
        return Some("先在项目正式发行页确认有没有 Windows x64 安装包；没有就告诉我，别猜文件名");
    }
    None
}

pub(super) fn foreign_note(os: ForeignOs) -> &'static str {
    match os {
        ForeignOs::Linux if windows() => {
            "装法写的是 Linux 命令，这台是 Windows；先查项目有没有 Windows 的装法，不要直接照抄"
        }
        ForeignOs::Linux => super::LINUX_NOTE,
        ForeignOs::Mac => {
            "装法写的是 macOS 命令或安装包，这台是 Windows；先查项目的 Windows 安装说明"
        }
        ForeignOs::Windows => super::WINDOWS_NOTE,
    }
}

pub(super) fn windows_hint(kind: Option<&TaskKind>) -> Option<&'static str> {
    if !windows() {
        return None;
    }
    match kind {
        Some(TaskKind::Video) => Some("先检查有没有 ffmpeg 可用于剪辑、转码和字幕"),
        Some(TaskKind::Watermark) => {
            Some("先检查有没有 ImageMagick 或 ffmpeg；需要额外安装或 AI 修补时先告诉我")
        }
        Some(TaskKind::Convert | TaskKind::Records | TaskKind::Writing) => {
            Some("先检查有没有 pandoc 或 LibreOffice 可以处理文档")
        }
        Some(TaskKind::Analysis) => {
            Some("先检查有没有可用的表格工具、Python 或 sqlite3，不假定已安装开发环境")
        }
        Some(TaskKind::Batch | TaskKind::Visual | TaskKind::General) | None => {
            Some("先检查有没有 magick（ImageMagick）或 cwebp 可以处理图片")
        }
        Some(TaskKind::Scrape) => {
            Some("先核实本机已有的公开网页读取工具；需要浏览器自动化时再检查 Playwright")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_host::fixture;

    #[test]
    fn windows_handoff_uses_windows_installation_and_platform_evidence() {
        let _host = fixture::set(Host::Windows);
        let win = super::super::detect_cautions("winget install example", "")
            .with_platforms(&["Windows".into()]);
        assert!(win.foreign.is_none() && win.ask.is_empty());
        let mac = super::super::detect_cautions("brew install --cask example", "")
            .with_platforms(&["macOS".into()]);
        assert_eq!(mac.foreign, Some(ForeignOs::Mac));
        assert!(mac.ask_text().unwrap().contains("不支持 Windows"));
        assert!(
            super::super::install_target(Some("app"), "example", Some("下载 .dmg 或 .exe"))
                .contains("Windows 安装说明")
        );
        let steps = super::super::direct_steps("批量改图片尺寸");
        assert!(steps[0].contains("Get-Command") && !steps[0].contains("sips"));
        assert!(!Host::Windows.excludes(&["Web".into()]));
    }
}
