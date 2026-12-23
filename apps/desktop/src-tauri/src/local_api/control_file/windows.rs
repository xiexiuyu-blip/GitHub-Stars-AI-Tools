//! 用进程令牌的用户 SID 创建受保护的 DACL；不依赖目录继承、用户名或外部命令。
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{offset_of, size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{addr_of, null, null_mut};
use windows_sys::Win32::Foundation::{LocalFree, ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Authorization::{
    GetSecurityInfo, SetSecurityInfo, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    AddAccessAllowedAce, EqualSid, GetAce, GetLengthSid, GetSecurityDescriptorControl,
    GetTokenInformation, InitializeAcl, InitializeSecurityDescriptor, SetSecurityDescriptorControl,
    SetSecurityDescriptorDacl, SetSecurityDescriptorOwner, TokenUser, ACCESS_ALLOWED_ACE,
    ACE_HEADER, ACL, ACL_REVISION, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    SECURITY_DESCRIPTOR, SE_DACL_PROTECTED, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, CREATE_NEW,
    FILE_ALL_ACCESS, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, WRITE_DAC,
};
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, SECURITY_DESCRIPTOR_REVISION,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

fn checked(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn status(code: u32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

fn denied<T>() -> io::Result<T> {
    Err(io::ErrorKind::PermissionDenied.into())
}

// SID 指向 TokenUser 的缓冲区。只在回调期间借用，绝不缓存或输出。
fn with_user_sid<T>(f: impl FnOnce(PSID) -> io::Result<T>) -> io::Result<T> {
    let mut raw = null_mut();
    // SAFETY: 只申请查询权限；成功后唯一交给 OwnedHandle 关闭。
    unsafe { checked(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw))? };
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut len = 0;
    let handle = token.as_raw_handle();
    let rc = unsafe { GetTokenInformation(handle, TokenUser, null_mut(), 0, &mut len) };
    let error = io::Error::last_os_error();
    if rc != 0
        || error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
        || (len as usize) < size_of::<TOKEN_USER>()
    {
        return Err(error);
    }
    let mut data = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
    let ptr = data.as_mut_ptr().cast();
    // SAFETY: data 按指针对齐且至少 len 字节；Win32 在缓冲区内返回 TOKEN_USER 和 SID。
    unsafe {
        checked(GetTokenInformation(handle, TokenUser, ptr, len, &mut len))?;
        f((*ptr.cast::<TOKEN_USER>()).User.Sid)
    }
}

fn with_user_acl<T>(sid: PSID, f: impl FnOnce(*mut ACL) -> io::Result<T>) -> io::Result<T> {
    // SAFETY: sid 来自活跃的 TokenUser，ACL 缓冲区按 DWORD 对齐并能容纳一条完整的允许 ACE。
    unsafe {
        let size = size_of::<ACL>()
            + offset_of!(ACCESS_ALLOWED_ACE, SidStart)
            + GetLengthSid(sid) as usize;
        let mut buffer = vec![0u32; size.div_ceil(size_of::<u32>())];
        let acl = buffer.as_mut_ptr().cast();
        checked(InitializeAcl(acl, size as u32, ACL_REVISION))?;
        checked(AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, sid))?;
        f(acl)
    }
}

pub(in crate::local_api) fn create_private(path: &Path) -> io::Result<File> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = dir.canonicalize()?.join(name);
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    wide.push(0);

    with_user_sid(|sid| {
        with_user_acl(sid, |acl| {
            // SAFETY: 绝对安全描述符、SID、ACL 和宽字符串都存活到 CreateFileW 返回。
            unsafe {
                let mut descriptor: SECURITY_DESCRIPTOR = zeroed();
                let sd: PSECURITY_DESCRIPTOR = (&mut descriptor as *mut SECURITY_DESCRIPTOR).cast();
                checked(InitializeSecurityDescriptor(
                    sd,
                    SECURITY_DESCRIPTOR_REVISION,
                ))?;
                checked(SetSecurityDescriptorOwner(sd, sid, 0))?;
                checked(SetSecurityDescriptorDacl(sd, 1, acl, 0))?;
                checked(SetSecurityDescriptorControl(
                    sd,
                    SE_DACL_PROTECTED,
                    SE_DACL_PROTECTED,
                ))?;
                let attributes = SECURITY_ATTRIBUTES {
                    nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: sd,
                    bInheritHandle: 0,
                };
                let raw = CreateFileW(
                    wide.as_ptr(),
                    FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    &attributes,
                    CREATE_NEW,
                    FILE_ATTRIBUTE_NORMAL,
                    null_mut(),
                );
                if raw == INVALID_HANDLE_VALUE {
                    return Err(io::Error::last_os_error());
                }
                Ok(File::from_raw_handle(raw))
            }
        })
    })
}

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: 这是 GetSecurityInfo 分配的完整缓冲区，所有者和 ACL 均为内部借用。
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn private_for(file: &File, sid: PSID) -> io::Result<bool> {
    let mut owner = null_mut();
    let mut dacl = null_mut();
    let mut raw = null_mut();
    // SAFETY: GetSecurityInfo 返回一致的快照；Descriptor 在最后一次访问 ACE 后才释放。
    unsafe {
        status(GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut raw,
        ))?;
        let descriptor = Descriptor(raw);
        if owner.is_null() || EqualSid(owner, sid) == 0 {
            return denied();
        }
        let mut control = 0;
        let mut revision = 0;
        checked(GetSecurityDescriptorControl(
            descriptor.0,
            &mut control,
            &mut revision,
        ))?;
        if dacl.is_null() || control & SE_DACL_PROTECTED == 0 || (*dacl).AceCount != 1 {
            return Ok(false);
        }
        let mut ptr = null_mut();
        checked(GetAce(dacl, 0, &mut ptr))?;
        let header = &*ptr.cast::<ACE_HEADER>();
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE as u8
            || header.AceFlags != 0
            || (header.AceSize as usize)
                != offset_of!(ACCESS_ALLOWED_ACE, SidStart) + GetLengthSid(sid) as usize
        {
            return Ok(false);
        }
        let ace = ptr.cast::<ACCESS_ALLOWED_ACE>();
        Ok((*ace).Mask == FILE_ALL_ACCESS
            && EqualSid(addr_of!((*ace).SidStart).cast_mut().cast(), sid) != 0)
    }
}

pub(in crate::local_api) fn current_user_only(file: &File) -> io::Result<bool> {
    with_user_sid(|sid| private_for(file, sid))
}

pub(in crate::local_api) fn open_private(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .access_mode(FILE_GENERIC_READ | WRITE_DAC)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    // SAFETY: 只检查已经打开的对象，不沿重解析点或硬链接修改别处文件的 ACL。
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = zeroed();
        checked(GetFileInformationByHandle(file.as_raw_handle(), &mut info))?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
            || info.nNumberOfLinks != 1
        {
            return denied();
        }
    }
    with_user_sid(|sid| {
        if !private_for(&file, sid)? {
            // 旧版沿用目录 ACL。只对当前用户拥有的文件在原句柄上收紧并回读，失败就不读内容。
            with_user_acl(sid, |acl| unsafe {
                status(SetSecurityInfo(
                    file.as_raw_handle(),
                    SE_FILE_OBJECT,
                    PROTECTED_DACL_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                    null_mut(),
                    null_mut(),
                    acl,
                    null(),
                ))
            })?;
            if !private_for(&file, sid)? {
                return denied();
            }
        }
        Ok(())
    })?;
    Ok(file)
}
