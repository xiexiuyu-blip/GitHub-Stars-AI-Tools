"""只对托管 Runner 的 .verify 库写一个合成标记，绝不打开正式库或新建空库。"""
import os
import sqlite3
import sys
import time
from contextlib import closing
from pathlib import Path

VERIFY_ID = "com.foxwork.fox-stars-lab.verify"
NAME = "fox-stars-lab.sqlite3"


def verify_db(db: Path, appdata: Path, mode: str) -> None:
    if db != appdata / VERIFY_ID / NAME or mode not in {"seed", "check", "mark-upgraded", "check-upgraded"}:
        raise ValueError("只接受独立身份生成的数据库")
    if not db.is_file():
        raise FileNotFoundError("应用没有生成验证库")
    if db.resolve() != appdata.resolve() / VERIFY_ID / NAME or db.stat().st_nlink != 1:
        raise ValueError("验证库不是独立资料目录下的普通文件")
    uri = db.as_uri() + ("?mode=rw" if mode in {"seed", "mark-upgraded"} else "?mode=ro")
    with closing(sqlite3.connect(uri, uri=True, timeout=10)) as cx, cx:
        if cx.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
            raise ValueError("验证库完整性检查失败")
        if not cx.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='repositories'").fetchone():
            raise ValueError("不是应用已初始化的验证库")
        if mode == "seed":
            cx.execute("CREATE TABLE win_01_smoke (marker TEXT PRIMARY KEY)")
            cx.execute("INSERT INTO win_01_smoke VALUES (?)", ("合成升级标记",))
        if mode == "mark-upgraded":
            _ = cx.execute("INSERT INTO win_01_smoke VALUES (?)", ("升级后新增标记",))
        expected = [("合成升级标记",)]
        if mode in {"mark-upgraded", "check-upgraded"}:
            expected.append(("升级后新增标记",))
        if cx.execute("SELECT marker FROM win_01_smoke ORDER BY marker").fetchall() != sorted(expected):
            raise ValueError("覆盖或卸载后，合成资料标记发生变化")


def paired_db(appdata: Path, kit: Path, *, restore: bool) -> None:
    db = appdata / VERIFY_ID / NAME
    pair = kit / "predecessor-paired.sqlite3"
    src, dst = (pair, db) if restore else (db, pair)
    if restore:
        if not pair.is_file() or pair.resolve() != kit.resolve() / pair.name or pair.stat().st_nlink != 1:
            raise ValueError("前序配对快照不是独立普通文件")
        db.parent.mkdir(exist_ok=False)
    else:
        verify_db(db, appdata, "check")
    with dst.open("xb"):
        pass
    deadline = time.monotonic() + 10

    def progress(_status: int, _remaining: int, _total: int) -> None:
        if time.monotonic() >= deadline:
            raise TimeoutError("配对快照未在时限内完成")

    with closing(sqlite3.connect(src.as_uri() + "?mode=ro", uri=True)) as source, \
            closing(sqlite3.connect(dst.as_uri() + "?mode=rw", uri=True)) as target:
        source.backup(target, pages=256, progress=progress)
        if target.execute("PRAGMA journal_mode=DELETE").fetchone() != ("delete",):
            raise ValueError("配对快照仍依赖 SQLite 副文件")
        if target.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
            raise ValueError("配对快照未通过完整性检查")
    if restore:
        verify_db(db, appdata, "check")


if __name__ == "__main__":
    if (sys.platform != "win32" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"
            or os.environ.get("GITHUB_ACTIONS") != "true"):
        raise SystemExit("只允许在托管 Windows Runner 访问验证库")
    appdata = Path(os.environ["APPDATA"])
    mode = sys.argv[1]
    if mode in {"save-pair", "restore-pair"}:
        paired_db(appdata, Path(os.environ["RUNNER_TEMP"]) / "win01-package", restore=mode == "restore-pair")
    else:
        verify_db(appdata / VERIFY_ID / NAME, appdata, mode)
