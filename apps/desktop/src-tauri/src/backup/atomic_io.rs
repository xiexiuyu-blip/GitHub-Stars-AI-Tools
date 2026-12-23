//! 同卷发布。临时目录归本次操作独占，冲突/失败不会按共享文件名清理。
use std::{fs, io, path::Path};

pub(super) fn scratch(parent: &Path) -> Result<tempfile::TempDir, String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".fsl-partial-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder
        .tempdir_in(parent)
        .map_err(|e| format!("创建专用临时目录失败：{e}"))
}

#[cfg(not(windows))]
pub(super) fn replace(src: &Path, dst: &Path) -> io::Result<()> {
    fs::rename(src, dst)
}

#[cfg(not(windows))]
pub(super) fn publish_new(src: &Path, dst: &Path) -> io::Result<()> {
    // tempfile 优先使用平台的 NOREPLACE；不支持时通过同卷硬链接发布。
    // AlreadyExists 后还要用同一份完整快照尝试下一个名字，不能删除源文件。
    let mut owned = tempfile::TempPath::try_from_path(src)?;
    owned.disable_cleanup(true);
    owned.persist_noclobber(dst).map_err(|err| err.error)
}

#[cfg(windows)]
pub(super) fn replace(src: &Path, dst: &Path) -> io::Result<()> {
    move_windows(src, dst, true)
}

#[cfg(windows)]
pub(super) fn publish_new(src: &Path, dst: &Path) -> io::Result<()> {
    move_windows(src, dst, false)
}

#[cfg(windows)]
fn move_windows(src: &Path, dst: &Path, replace: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    // 规范化已存在的父目录而不是目标（目标可能还不存在），保留扩展盘符和 UNC。
    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let absolute = fs::canonicalize(dir)?.join(name);
        let mut value: Vec<_> = absolute.as_os_str().encode_wide().collect();
        if value.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        value.push(0);
        Ok(value)
    }
    let src = wide(src)?;
    let dst = wide(dst)?;
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    // 两个宽字符串带终止符且在调用期间有效。不设 COPY_ALLOWED，不会退化为跨卷复制。
    if unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), flags) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
