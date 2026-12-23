//! 本机 API 控制文件。写入只发布完整的私有文件，出错不清空旧令牌。
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use tempfile::{Builder, NamedTempFile};

#[cfg(windows)]
pub(super) mod windows;
const MAX_BYTES: usize = 1024 * 1024;
const PERMISSION_ERROR: &str = "本地 API 配置不可安全读写，请检查当前用户对应用数据目录的权限。";

pub(super) fn read(path: &Path) -> Result<Value, String> {
    let file = match open_private(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(json!({})),
        Err(_) => return Err(PERMISSION_ERROR.to_owned()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PERMISSION_ERROR)?;
    if bytes.len() <= MAX_BYTES {
        if let Ok(value @ Value::Object(_)) = serde_json::from_slice(&bytes) {
            return Ok(value);
        }
    }
    Err("本地 API 配置格式或大小异常，未覆盖原文件。请先检查并恢复配置。".to_owned())
}

fn directory(path: &Path) -> io::Result<&Path> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    Ok(dir)
}

// 锁单独的稳定文件而不是即将被替换的控制文件。锁文件为空，进程退出时 OS 自动解锁。
pub(super) fn lock(path: &Path) -> Result<File, String> {
    directory(path).map_err(|_| PERMISSION_ERROR)?;
    let path = path.with_extension("lock");
    let guard = match create_private(&path) {
        Ok(guard) => guard,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            open_private(&path).map_err(|_| PERMISSION_ERROR)?
        }
        Err(_) => return Err(PERMISSION_ERROR.to_owned()),
    };
    guard
        .lock()
        .map_err(|_| "本地 API 配置锁不可用，请稍后重试。")?;
    Ok(guard)
}

pub(super) fn staging_file(dir: &Path) -> io::Result<NamedTempFile> {
    let staged = Builder::new()
        .prefix(".fox-stars-control-")
        .make_in(dir, create_private)?;
    #[cfg(windows)]
    if !windows::current_user_only(staged.as_file())? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(staged)
}

pub(super) fn write(path: &Path, value: &Value) -> Result<(), String> {
    let dir = directory(path).map_err(|_| PERMISSION_ERROR)?;
    let bytes = serde_json::to_vec(value).map_err(|_| "本地 API 配置编码失败。")?;
    if bytes.len() > MAX_BYTES {
        return Err("本地 API 配置过大，未覆盖原文件。".to_owned());
    }
    // canonicalize 在 Windows 上也给出长路径形式；两端始终位于同一目录、同一卷。
    let dir = dir.canonicalize().map_err(|_| PERMISSION_ERROR)?;
    let name = path.file_name().ok_or(PERMISSION_ERROR)?;
    let mut temp = staging_file(&dir).map_err(|_| PERMISSION_ERROR)?;
    temp.write_all(&bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| PERMISSION_ERROR)?;
    // persist 在 Windows 用 MoveFileExW(REPLACE_EXISTING)，不会先删除旧文件或复制旧 DACL。
    temp.persist(dir.join(name))
        .map_err(|_| "本地 API 配置替换失败，原配置未变。请关闭占用文件的程序后重试。")?;
    Ok(())
}

#[cfg(unix)]
fn create_private(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(unix)]
fn open_private(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    // SAFETY: geteuid 不取参数，也不接触进程外的凭据。
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.uid() != unsafe { libc::geteuid() }
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if metadata.mode() & 0o077 != 0 {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

#[cfg(windows)]
use windows::{create_private, open_private};

#[cfg(not(any(unix, windows)))]
fn create_private(_: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}
#[cfg(not(any(unix, windows)))]
fn open_private(_: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}
