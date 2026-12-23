use super::*;
use std::fs;

fn node_file(root: &Path, under_programs: bool) -> PathBuf {
    let base = if under_programs {
        root.join("Programs")
    } else {
        root.to_owned()
    };
    let dir = base.join("nodejs");
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("node.exe");
    fs::write(&exe, b"synthetic fixture, never executed").unwrap();
    exe
}

#[test]
fn win01_probe_standard_roots_in_order_without_running_node() {
    let tmp = tempfile::tempdir().unwrap();
    let native = tmp.path().join("程序 文件");
    let x86 = tmp.path().join("程序 文件 (x86)");
    let local = tmp.path().join("本机 资料");
    let probe = || windows_node(Some(native.clone()), Some(x86.clone()), Some(local.clone()));

    assert_eq!(probe(), None);
    let user_node = node_file(&local, true);
    let x86_node = node_file(&x86, false);
    let native_node = node_file(&native, false);
    assert_eq!(probe(), Some(native_node.clone()));
    fs::remove_file(&native_node).unwrap();
    fs::create_dir(&native_node).unwrap();
    fs::write(native_node.with_extension("cmd"), b"not a node executable").unwrap();
    assert_eq!(probe(), Some(x86_node.clone()));
    fs::remove_file(x86_node).unwrap();
    assert_eq!(probe(), Some(user_node));
}

#[test]
fn win01_ignores_missing_relative_and_parent_traversing_install_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("programs");
    fs::create_dir(&base).unwrap();
    node_file(tmp.path(), false);
    assert_eq!(windows_node(None, None, None), None);
    assert_eq!(windows_node(Some(PathBuf::from(".")), None, None), None);
    assert_eq!(windows_node(Some(base.join("..")), None, None), None);
}

#[cfg(windows)]
#[test]
fn win01_windows_install_roots_reject_unc_devices_and_drive_relative_paths_without_io() {
    for valid in [r"X:\程序 文件", r"\\?\X:\程序 文件"] {
        assert!(local_install_root(Path::new(valid)));
    }
    for invalid in [
        r"X:程序",
        r"\程序",
        r"\\host.invalid\share\程序",
        r"\\?\UNC\host.invalid\share",
        r"\\.\pipe\unused",
        r"X:\程序\..\其他",
    ] {
        assert!(!local_install_root(Path::new(invalid)));
    }
}

#[test]
fn win01_setup_uses_only_the_bundled_script_and_preserves_json_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let resource = tmp.path().join("随包 资源");
    let node = node_file(tmp.path(), false);
    fs::create_dir(&resource).unwrap();
    let script = resource.join("fox-stars-lab-mcp-server.mjs");
    let status = || setup_from_paths(Some(node.clone()), &resource, true);
    assert!(status().script.is_none());
    fs::create_dir(&script).unwrap();
    assert!(status().script.is_none());
    fs::remove_dir(&script).unwrap();
    fs::write(&script, b"// fixture").unwrap();
    assert_eq!(
        serde_json::to_value(status()).unwrap(),
        serde_json::json!({
            "node": node, "script": script, "hasSearchToken": true
        })
    );
    let absent = setup_from_paths(None, &resource, false);
    assert!(!absent.search_configured);
    assert!(absent.node.is_none());
}

#[cfg(unix)]
#[test]
fn win01_unix_keeps_executable_symlinks_and_skips_non_executables() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let tmp = tempfile::tempdir().unwrap();
    let plain = tmp.path().join("plain");
    let binary = tmp.path().join("node-bin");
    let link = tmp.path().join("node");
    fs::write(&plain, b"fixture").unwrap();
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).unwrap();
    fs::write(&binary, b"fixture").unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
    symlink(&binary, &link).unwrap();
    assert_eq!(unix_node([plain, link.clone()]), Some(link));
}
