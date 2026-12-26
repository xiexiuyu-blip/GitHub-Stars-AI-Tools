//! DATA-01.6 跨系统交接。常规单测只走本机模拟，真实回执只由指定平台的显式任务写出。
mod fixture;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    source: String,
    commit: String,
    run: String,
    schema: String,
    file: String,
    sha256: String,
    wal_marker: String,
    previous_sha256: Option<String>,
}

fn digest(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

struct Run {
    root: PathBuf,
    commit: String,
    run: String,
}

impl Run {
    fn marker(&self, source: &str) -> String {
        format!("已提交 · {source} · {} · {}", self.commit, self.run)
    }

    fn write(&self, source: &str, dir: &Path, previous: Option<String>) {
        let out = self.root.join(source);
        fs::create_dir(&out).unwrap();
        let marker = self.marker(source);
        let file = fixture::export(dir, &out, &marker, previous.is_some());
        let sha256 = digest(&out.join(&file));
        assert_ne!(previous.as_ref(), Some(&sha256));
        let receipt = Receipt {
            source: source.into(),
            commit: self.commit.clone(),
            run: self.run.clone(),
            schema: "046".into(),
            file,
            sha256,
            wal_marker: marker,
            previous_sha256: previous,
        };
        fs::write(
            out.join("receipt.json"),
            serde_json::to_vec_pretty(&receipt).unwrap(),
        )
        .unwrap();
        println!("DATA-01.6 {}", serde_json::to_string(&receipt).unwrap());
    }

    fn packet(&self, source: &str, previous: Option<&str>) -> Result<(PathBuf, Receipt), String> {
        let dir = self.root.join(source);
        if !dir.is_dir() || dir.is_symlink() {
            return Err("缺少指定来源的交接目录".into());
        }
        let receipt = dir.join("receipt.json");
        if !receipt.is_file() || receipt.is_symlink() {
            return Err("缺少交接回执".into());
        }
        let r: Receipt = serde_json::from_slice(&fs::read(receipt).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if r.source != source
            || r.commit != self.commit
            || r.run != self.run
            || r.schema != "046"
            || r.wal_marker != self.marker(source)
            || r.previous_sha256.as_deref() != previous
            || Some(r.sha256.as_str()) == previous
        {
            return Err("来源、版本、运行或输入摘要不符".into());
        }
        let stamp = r
            .file
            .strip_prefix("manual-")
            .and_then(|s| s.strip_suffix(".sqlite3"))
            .ok_or("非手动备份")?;
        if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err("文件名不合法".into());
        }
        let file = dir.join(&r.file);
        if !file.is_file() || file.is_symlink() || digest(&file) != r.sha256 {
            return Err("备份摘要不符".into());
        }
        Ok((file, r))
    }

    fn send(&self) {
        let dir = tempfile::tempdir().unwrap();
        self.write("macos-arm64", dir.path(), None);
    }

    fn relay(&self) {
        let (file, mac) = self.packet("macos-arm64", None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        fixture::restore(dir.path(), &file, &mac.wal_marker, false);
        self.write("windows-x64", dir.path(), Some(mac.sha256));
    }

    fn receive(&self) {
        let (_, mac) = self.packet("macos-arm64", None).unwrap();
        let (file, win) = self.packet("windows-x64", Some(&mac.sha256)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        fixture::restore(dir.path(), &file, &win.wal_marker, true);
        let db =
            rusqlite::Connection::open(dir.path().join(crate::storage::SQLITE_DATABASE_FILE_NAME))
                .unwrap();
        assert_eq!(
            super::strings(&db, "SELECT title FROM local_captures WHERE id='l2'"),
            [mac.wal_marker]
        );
        println!(
            "DATA-01.6 已恢复 {} {} {} → {}",
            self.commit, self.run, mac.sha256, win.sha256
        );
    }
}

#[test]
fn data_016() {
    let Some(stage) = env::var_os("FSL_DATA016_STAGE") else {
        // 本机闭环只证明流程，临时目录随用例销毁，回执不可用于跨端验收。
        let temp = tempfile::tempdir().unwrap();
        let run = Run {
            root: temp.path().into(),
            commit: "simulation".into(),
            run: "local".into(),
        };
        run.send();
        assert!(run.packet("windows-x64", None).is_err());
        run.relay();
        run.receive();
        let (_, mac) = run.packet("macos-arm64", None).unwrap();
        assert!(run.packet("windows-x64", Some("wrong")).is_err());
        let (reply, _) = run.packet("windows-x64", Some(&mac.sha256)).unwrap();
        let stale = Run {
            commit: "different".into(),
            ..run
        };
        assert!(stale.packet("windows-x64", Some(&mac.sha256)).is_err());
        fs::write(reply, b"wrong").unwrap();
        let run = Run {
            commit: "simulation".into(),
            ..stale
        };
        assert!(run.packet("windows-x64", Some(&mac.sha256)).is_err());
        return;
    };
    let run = Run {
        root: PathBuf::from(env::var_os("FSL_DATA016_DIR").unwrap())
            .canonicalize()
            .unwrap(),
        commit: env::var("FSL_DATA016_COMMIT").unwrap(),
        run: env::var("FSL_DATA016_RUN").unwrap(),
    };
    let allowed = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/verification")
        .canonicalize()
        .unwrap();
    assert!(run.root.starts_with(&allowed) && run.root != allowed);
    assert!(run.commit.len() == 40 && run.commit.bytes().all(|b| b.is_ascii_hexdigit()));
    let (id, attempt) = run.run.split_once('-').unwrap();
    assert!(id.parse::<u64>().unwrap() > 0 && attempt.parse::<u64>().unwrap() > 0);
    match (stage.to_str().unwrap(), env::consts::OS, env::consts::ARCH) {
        ("mac-export", "macos", "aarch64") => run.send(),
        ("win-relay", "windows", "x86_64") => run.relay(),
        ("mac-restore", "macos", "aarch64") => run.receive(),
        _ => panic!("平台与交接阶段不一致"),
    }
}
