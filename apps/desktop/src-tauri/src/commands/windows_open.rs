#[cfg(windows)]
pub(super) fn open(target: &std::ffi::OsStr) -> bool {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            verb: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
    }
    with_target(target.encode_wide(), |wide| {
        // SAFETY: 唯一目标是已验证的目录或 HTTP(S) URL；宽字符串有效至调用返回。无脚本、参数或工作目录。
        unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                windows_open_verb().as_ptr(),
                wide.as_ptr(),
                ptr::null(),
                ptr::null(),
                1,
            ) as isize
        }
    })
}

#[cfg(windows)]
fn windows_open_verb() -> &'static [u16; 5] {
    &[b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0]
}

pub(super) fn with_target(
    input: impl Iterator<Item = u16>,
    open: impl FnOnce(&[u16]) -> isize,
) -> bool {
    let mut wide: Vec<u16> = input.collect();
    if wide.is_empty() || wide.contains(&0) {
        return false;
    }
    wide.push(0);
    open(&wide) > 32
}
