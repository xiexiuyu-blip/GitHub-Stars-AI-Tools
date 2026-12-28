"""从仓库根目录运行。仅使用当次生成的合成数据及本地历史 Git 对象，绝不启动应用。"""
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile

from offline_runtime import offline_cargo_env
import release_readiness
import release_target
from upgrade_check import check_path, compare, connect, version

ROOT = Path(__file__).resolve().parents[2]
TAURI = Path("apps/desktop/src-tauri")
OLD = {"039": "50274e461aff05950b443f51df5597e86531a952",
       "040": "c4a218082402b5c461ae9ff0086d0b310b0fd933",
       "041": "7a4fa977230eb08cd882f8af909b38db0fb1eb5c",
       "042": "e5e124793c6a750511fe061a7caf55745b0b41d4",
       "043": "abb8e56c25ecc635e955f901435749bf0e7b5420",
       "044": "9ddfc51addafcdd0dc3021242eb6487ceae94e2e",
       "045": "eb4c41d6be1779c8bf4f6460681ea3c61d5a61ac",
       "046": release_target.PREVIOUS_COMMIT}
TARGET_SCHEMA = 46

# 仅把这个测试追加到临时检出的旧代码中，原迁移、详情读取与库内视图均由对应版本提供。
DRIVER = r'''
#[test]
fn m1_open_paired_preimage() {
    let expected = env!("FSL_EXPECT_SCHEMA");
    assert_eq!(env!("CARGO_PKG_VERSION"), env!("FSL_EXPECT_VERSION"));
    let path = std::path::PathBuf::from(env!("FSL_ROLLBACK_COPY"));
    assert_eq!(crate::db::migrations::latest_migration().version, expected);
    for _ in 0..2 {
        let report = crate::db::migrations::migrate_database(&path).unwrap();
        assert!(report.applied.is_empty() && report.backup_path.is_none());
        let detail = crate::library_view::get_library_detail(&path, "acct:42").unwrap();
        assert_eq!(detail.item.id, "acct:42");
        assert_eq!(detail.item.full_name, "fox/new");
        assert_eq!(detail.item.reading_status, "in_use");
        let c = rusqlite::Connection::open(&path).unwrap();
        let valid: bool = c.query_row("SELECT
          (SELECT max(version) FROM schema_migrations)=?1 AND
          EXISTS (SELECT 1 FROM v_public_repositories WHERE id='acct:42' AND note_md='人工笔记'
            AND rating=5 AND summary_zh='人工摘要' AND json_extract(tags_json,'$[0]')='我的标签') AND
          EXISTS (SELECT 1 FROM inbox_items WHERE repository_id='acct:42' AND user_note='个人标记') AND
          EXISTS (SELECT 1 FROM ai_jobs WHERE id='used' AND input_tokens+output_tokens=1000) AND
          NOT EXISTS (SELECT 1 FROM inbox_items WHERE id='later') AND
          NOT EXISTS (SELECT 1 FROM ai_jobs WHERE id='later-used') AND
          NOT EXISTS (SELECT 1 FROM pragma_foreign_key_check)",[expected],|r|r.get(0)).unwrap();
        assert!(valid);
        if expected == "046" {
            let valid: bool = c.query_row("SELECT
              EXISTS (SELECT 1 FROM discover_channels c JOIN discover_channel_snapshots s
                ON c.id=s.channel_id WHERE name='演练频道' AND items_json='[]') AND
              EXISTS (SELECT 1 FROM reading_sources JOIN reading_translations USING(repo_id,source_kind)
                WHERE markdown='public' AND translated_json='[]') AND
              EXISTS (SELECT 1 FROM ai_spend_requests WHERE request_id='anonymous-spend'
                AND account_id IS NULL AND input_tokens+output_tokens=1000)", [], |r|r.get(0)).unwrap();
            assert!(valid);
        }
        if expected>="043" {
            assert_eq!(c.query_row("SELECT count(*) FROM local_targets WHERE github_repository_id='42'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        }
        if expected>="042" {
            assert_eq!(c.query_row("SELECT count(*) FROM local_receipts JOIN local_origins USING(source_id)",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        }
    }
}
'''


def run_case(root, case, env):
    env = offline_cargo_env(env, root / TAURI / "Cargo.toml")
    # 本轮导出器校验目录必须直属临时根。演练已独占该根，不能再套一层测试目录。
    command = ["tools/cards/run.sh", "rust-test", case]
    if root == ROOT:
        assert case == "data_upgrade::rehearsal::paired_preimage_and_preserved_writes"
        command = ["cargo", "test", "--offline", "--locked", "--manifest-path", str(TAURI/"Cargo.toml"),
                   "--lib", "db::migrations::"+case, "--", "--exact"]
    result = subprocess.run(command, cwd=root, env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if result.returncode or "test result: ok. 1 passed;" not in result.stdout:
        raise RuntimeError(f"{case} 未通过或没有准确命中\n{result.stdout[-1800:]}")


def digest(path):
    with path.open('rb') as stream:
        h = hashlib.sha256()
        for part in iter(lambda: stream.read(1048576), b''):
            h.update(part)
        return h.digest()


def pair(folder, number, commit, target, candidate):
    if OLD.get(number) != commit:
        raise RuntimeError("旧程序与快照登记不匹配")
    info = release_readiness.validate_pair(commit, candidate)
    if info["before"] != number or int(info["after"]) != TARGET_SCHEMA:
        raise RuntimeError("配对程序迁移号不符")
    versions = info["sourceVersion"], info["targetVersion"]
    before, upgraded, preserved = [folder/f"{number}-{kind}.db" for kind in ("before", "upgraded", "preserved")]
    hashes = [digest(p) for p in (before, upgraded, preserved)]
    check = compare(before, upgraded, versions=versions)
    if not check["ok"] or check["before"] != int(number) or check["after"] != TARGET_SCHEMA:
        raise RuntimeError(f"配套快照不一致 {check}")
    old = folder / number
    old.mkdir()
    # 固定对象，不依赖当前工作树里的旧版文件，也不移动任何分支。
    with tempfile.TemporaryFile() as source:
        subprocess.run(["git", "archive", commit, "apps/desktop", "docs", "packages", "tools/cards/run.sh", "tools/dev-ui",
                        *(["tools/mcp", "LICENSE"] if number >= "042" else []),
                        *(["tools/cards/rust_scratch.py"] if number >= "043" else [])],
                       cwd=ROOT, stdout=source, check=True)
        source.seek(0)
        subprocess.run(["tar", "-xf", "-"], cwd=old, stdin=source, check=True)
    # Tauri 宏要求目录存在。这是数据库测试，不加载前端或启动窗口。
    (old/"apps/desktop/dist").mkdir(exist_ok=True)
    runtime = ROOT/TAURI/"runtime"
    if runtime.is_dir():
        shutil.copytree(runtime, old/TAURI/"runtime", dirs_exist_ok=True)
    with (old/TAURI/"src/lib.rs").open("a") as f:
        f.write(DRIVER)
    restored = old/"paired-copy.sqlite3"
    shutil.copyfile(before, restored)
    with closing(connect(check_path(restored))) as db:
        if version(db) != int(number) or digest(restored) != hashes[0]:
            raise RuntimeError("禁止把不匹配的库交给旧程序")
    run_case(old, "m1_open_paired_preimage", dict(os.environ, CARGO_NET_OFFLINE="true",
             CARGO_TARGET_DIR=str(target), TMPDIR=str(folder), TMP=str(folder), TEMP=str(folder),
             FSL_EXPECT_SCHEMA=number, FSL_EXPECT_VERSION=info["sourceVersion"],
             FSL_ROLLBACK_COPY=str(restored)))
    with closing(connect(check_path(preserved))) as db:
        if db.execute("SELECT count(*) FROM local_captures JOIN local_origins ON id=source_id WHERE note='待还原'").fetchone() != (1,):
            raise RuntimeError("本机原文或出处未保全")
        if (version(db) != TARGET_SCHEMA or db.execute("""SELECT
          (SELECT count(*) FROM inbox_items WHERE id='later' AND user_note='升级后新增'),
          (SELECT count(*) FROM annotations WHERE repo_id='acct:42' AND note_md='升级后修改'),
          (SELECT sum(input_tokens+output_tokens) FROM ai_jobs WHERE status='succeeded'),
          (SELECT sum(input_tokens+output_tokens) FROM ai_spend_requests WHERE account_id IS NULL AND settled_at IS NOT NULL)""").fetchone() != (1,1,1020,1000)):
            raise RuntimeError("升级后新增资料或账本未保全")
    if hashes != [digest(p) for p in (before,upgraded,preserved)]:
        raise RuntimeError("快照被修改")
    # 同行数的内容变化也必须报错，且输出中没有正文。
    damaged = old/"mismatch.db"
    shutil.copyfile(upgraded, damaged)
    with closing(sqlite3.connect(damaged)) as db:
        db.execute("UPDATE annotations SET note_md='altered' WHERE repo_id='acct:42'")
        db.commit()
    mismatch = compare(before, damaged, versions=versions)
    if mismatch["ok"] or mismatch["checks"]["annotations"]:
        raise RuntimeError("未发现笔记差异")
    print(json.dumps(dict(schema=number, commit=commit, candidate=candidate, **info,
                          candidateReopens=2, restoredStarts=2, checks=check["checks"],
                          preserved=True, snapshotsUnchanged=True, mismatchRejected=True)),flush=True)


def main():
    candidate = release_readiness.git("rev-parse", "HEAD")
    if release_readiness.git("status", "--porcelain"):
        raise RuntimeError("须从干净候选提交演练")
    release_readiness.check_version(release_target.VERSION)
    with tempfile.TemporaryDirectory(prefix="fsl-rehearsal-") as temp:
        folder = Path(tempfile.mkdtemp(prefix='fsl-rollback-', dir=temp)).resolve()
        run_case(ROOT, "data_upgrade::rehearsal::paired_preimage_and_preserved_writes",
                 dict(os.environ,CARGO_NET_OFFLINE="true",TMPDIR=temp,TMP=temp,TEMP=temp,
                      FSL_SYNTHETIC_REHEARSAL=str(folder)))
        target = folder/"build"
        # APFS 写时复制仅为复用第三方编译缓存。旧程序仍在独立目录按旧源和测试驱动重新构建。
        if sys.platform == "darwin" and (ROOT/TAURI/"target").is_dir():
            subprocess.run(["cp","-cR",ROOT/TAURI/"target",target],check=True)
        if tuple(OLD) != ("039","040","041","042","043","044","045","046"):
            raise RuntimeError("缺少已发布的配套旧程序")
        for number,commit in OLD.items():
            pair(folder, number, commit, target, candidate)
        if (release_readiness.git("rev-parse", "HEAD") != candidate
                or release_readiness.git("status", "--porcelain")):
            raise RuntimeError("演练期间候选发生变化")


if __name__ == "__main__":
    main()
