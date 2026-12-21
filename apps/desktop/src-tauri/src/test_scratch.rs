//! 测试库、控制文件、迁移备份和 SQLite 旁文件由同一目录持有。
//! 先创建守卫，再打开连接。连接按逆序释放，最后回收整个目录。
use std::{
    ops::Deref,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(crate) struct Scratch {
    _owner: tempfile::TempDir,
    path: PathBuf,
}

impl Scratch {
    pub(crate) fn directory() -> Self {
        let owner = tempfile::Builder::new()
            .prefix("fsl-test-")
            .tempdir()
            .unwrap();
        Self {
            path: owner.path().to_owned(),
            _owner: owner,
        }
    }

    pub(crate) fn database() -> Self {
        let mut scratch = Self::directory();
        scratch.path.push("fox-stars-lab.sqlite3");
        scratch
    }
}

impl Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        self
    }
}

pub(crate) fn non_unicode_filename() -> std::ffi::OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(b"lab-\xff.sqlite3".to_vec())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[0x0061, 0xd800, 0x0062])
    }
}

#[test]
fn concurrent_databases_are_removed_on_success_and_unwind() {
    use std::{fs, thread};
    let neighbor = Scratch::database();
    fs::write(&neighbor, b"other session").unwrap();
    let mut roots = Vec::new();
    let workers: Vec<_> = (0..4)
        .map(|index| {
            let db = Scratch::database();
            let root = db.parent().unwrap().to_owned();
            assert!(!roots.contains(&root));
            roots.push(root.clone());
            thread::spawn(move || {
                let conn = rusqlite::Connection::open(&db).unwrap();
                conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(a);")
                    .unwrap();
                fs::write(root.join("control.json"), b"fixture").unwrap();
                fs::create_dir(root.join("cache")).unwrap();
                if index == 0 {
                    panic!("模拟测试断言失败");
                }
            })
        })
        .collect();
    for (i, worker) in workers.into_iter().enumerate() {
        assert_eq!(worker.join().is_err(), i == 0);
    }
    assert!(roots.iter().all(|dir| !dir.exists()));
    assert_eq!(fs::read(&neighbor).unwrap(), b"other session");
}
