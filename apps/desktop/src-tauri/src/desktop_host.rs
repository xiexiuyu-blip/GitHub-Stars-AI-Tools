//! 发布桌面端的用户环境，用于找方案的筛选和给助手的安装说明。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Host {
    Mac,
    Windows,
}

impl Host {
    pub(crate) fn current() -> Self {
        #[cfg(test)]
        if let Some(host) = fixture::get() {
            return host;
        }
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Mac
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Mac => "macOS",
            Self::Windows => "Windows",
        }
    }

    pub(crate) fn excludes(self, platforms: &[String]) -> bool {
        let mut specified = false;
        for platform in platforms {
            let name = platform.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            specified = true;
            if matches!(name.as_str(), "web" | "cross")
                || match self {
                    Self::Mac => matches!(name.as_str(), "macos" | "mac" | "darwin"),
                    Self::Windows => matches!(name.as_str(), "windows" | "win" | "win32"),
                }
            {
                return false;
            }
        }
        specified
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::Host;
    use std::cell::Cell;
    thread_local! { static HOST: Cell<Option<Host>> = const { Cell::new(None) }; }
    pub(super) fn get() -> Option<Host> {
        HOST.get()
    }

    #[must_use]
    pub(crate) struct Reset(Option<Host>);
    pub(crate) fn set(host: Host) -> Reset {
        Reset(HOST.replace(Some(host)))
    }
    impl Drop for Reset {
        fn drop(&mut self) {
            HOST.set(self.0);
        }
    }
}
