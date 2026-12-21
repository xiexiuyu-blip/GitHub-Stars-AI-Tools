"""只对托管 Runner 的 .verify 库写一个合成标记，绝不打开正式库或新建空库。"""
import os
import sqlite3
import sys
from contextlib import closing
from pathlib import Path

VERIFY_ID = "com.foxwork.fox-stars-lab.verify"
NAME = "fox-stars-lab.sqlite3"


def verify_db(db, appdata, mode):
    if db != appdata / VERIFY_ID / NAME or mode not in {"seed", "check"}:
        raise ValueError("只接受独立身份生成的数据库")
    if not db.is_file():
        raise FileNotFoundError("应用没有生成验证库")
    if db.resolve() != appdata.resolve() / VERIFY_ID / NAME or db.stat().st_nlink != 1:
        raise ValueError("验证库不是独立资料目录下的普通文件")
    uri = db.as_uri() + ("?mode=rw" if mode == "seed" else "?mode=ro")
    with closing(sqlite3.connect(uri, uri=True, timeout=10)) as cx, cx:
        if cx.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
            raise ValueError("验证库完整性检查失败")
        if not cx.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='repositories'").fetchone():
            raise ValueError("不是应用已初始化的验证库")
        if mode == "seed":
            cx.execute("CREATE TABLE win_01_smoke (marker TEXT PRIMARY KEY)")
            cx.execute("INSERT INTO win_01_smoke VALUES (?)", ("合成升级标记",))
        if cx.execute("SELECT marker FROM win_01_smoke").fetchall() != [("合成升级标记",)]:
            raise ValueError("覆盖或卸载后，合成资料标记发生变化")


if __name__ == "__main__":
    if (sys.platform != "win32" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"
            or os.environ.get("GITHUB_ACTIONS") != "true"):
        raise SystemExit("只允许在托管 Windows Runner 访问验证库")
    appdata = Path(os.environ["APPDATA"])
    verify_db(appdata / VERIFY_ID / NAME, appdata, sys.argv[1])
