"""DATA-01 单账号离线核对。只读已关闭的独立 SQLite 快照，不跟随链接，不输出业务内容。"""
import argparse
import json
from contextlib import closing
from itertools import zip_longest
from pathlib import Path
import re
import sqlite3
import subprocess
import sys

import release_readiness
import release_target

# 只比较升级前已经存在的业务列。新列和历史改名回执单独核对。
TABLES = ("repositories", "annotations", "tags", "repo_tags", "repo_ai_documents",
          "inbox_items", "ai_jobs", "jobs", "repo_readmes", "kg_edges")
SOURCES = ("capture_sources", "capture_source_links", "capture_source_receipts")


def check_path(value):
    path = Path(value).absolute()
    def guard(candidate):
        if any(x.lower().startswith("com.foxwork.fox-stars-lab") or
               x.lower() in ("applications", "application support") for x in candidate.parts):
            raise ValueError

    guard(path)
    aliases = (Path("/var"), Path("/tmp")) if sys.platform == "darwin" else ()
    if path.is_symlink() or any(x.is_symlink() for x in path.parents if x not in aliases):
        raise ValueError
    path = path.resolve(strict=True)
    guard(path)
    if not path.is_file() or path.stat().st_nlink != 1:
        raise ValueError
    if any(Path(str(path) + suffix).exists() for suffix in ("-wal", "-shm", "-journal")):
        raise ValueError
    return path


def connect(path):
    return sqlite3.connect(path.as_uri()+"?mode=ro&immutable=1", uri=True)


def version(c):
    c.execute("PRAGMA query_only=ON")
    c.execute("PRAGMA temp_store=MEMORY")
    if c.execute("PRAGMA integrity_check").fetchall() != [("ok",)] or c.execute("PRAGMA foreign_key_check").fetchone():
        raise ValueError
    rows = c.execute("SELECT version FROM schema_migrations ORDER BY version").fetchall()
    if len(rows) not in (39,40,41,42,43,44,45,46) or rows != [(f"{i:03}",) for i in range(1,len(rows)+1)]:
        raise ValueError
    names = c.execute("SELECT name FROM schema_migrations WHERE version >= '039' ORDER BY version")
    expected = [("discover_feeds",), ("capture_sources_v2",), ("capture_reconcile_v2",), ("local_captures",), ("local_project_identity",), ("spend_scope_ledger",), ("reading_translation_cache",), ("discover_saved_channels",)]
    if names.fetchall() != expected[:len(rows)-38]:
        raise ValueError
    if len(rows) >= 45:
        c.execute("SELECT repo_id,full_name,source_kind,source_path,git_ref,revision,markdown,fetched_at,etag FROM reading_sources LIMIT 0")
        c.execute("SELECT scope,repo_id,source_kind,source_path,segment_hash,target_language,segmentation_version,prompt_version,translated_json,saved_at FROM reading_translations LIMIT 0")
    if len(rows) >= 46:
        c.execute("SELECT id,owner_key,name,position,source,rules_version,rules_json,revision FROM discover_channels LIMIT 0")
        c.execute("SELECT channel_id,captured_at,page,items_json FROM discover_channel_snapshots LIMIT 0")
    if c.execute("SELECT count(*) FROM github_accounts").fetchone()[0] > 1:
        raise ValueError
    return len(rows)


def equal(left, right):
    missing = object()
    return all(a == b for a,b in zip_longest(left,right,fillvalue=missing))


def compare_table(a,b,table,empty=False,*,keep_renames=False):
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", table):
        raise ValueError
    cols = [row[1] for row in a.execute(f'PRAGMA table_info("{table}")')]
    if empty:
        return b.execute(f'SELECT count(*) FROM "{table}"').fetchone()[0] == 0
    if not cols or not set(cols).issubset({r[1] for r in b.execute(f'PRAGMA table_info("{table}")')}):
        raise ValueError
    names = ",".join('"'+x.replace('"','""')+'"' for x in cols)
    sql = f'SELECT {names} FROM "{table}"'
    order = " ORDER BY "+",".join(f"{i+1} COLLATE BINARY" for i in range(len(cols)))
    where = " WHERE coalesce(idempotency_key,'') NOT GLOB 'stars-rename:v1:*'" if table=="jobs" and not keep_renames else ""
    return equal(a.execute(sql+where+order),b.execute(sql+order))


def same_schema_checks(a, b):
    # 同结构时连登记、旧改名回执和未迁移的其他业务表一起检查。只输出固定字段名。
    rows = release_readiness.migration_rows(release_readiness.REGISTRY.read_text(encoding="utf8"))
    for db in (a, b):
        if db.execute("SELECT version,name FROM schema_migrations ORDER BY version").fetchall() != rows:
            raise ValueError
    definition = "SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY type,name"
    if not equal(a.execute(definition), b.execute(definition)):
        raise ValueError
    tables = {row[0] for row in a.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    known = set(TABLES + SOURCES + (
        "schema_migrations", "github_accounts", "reading_sources", "reading_translations",
        "ai_spend_requests", "discover_channels", "discover_channel_snapshots", "local_project_urls",
        "local_captures", "local_receipts", "local_targets", "local_origins",
        "repository_renames", "capture_star_imports"))
    if not known.issubset(tables):
        raise ValueError
    checks = {name: compare_table(a, b, name, keep_renames=True) for name in sorted(known)}
    checks["account"] = checks["github_accounts"]
    checks["otherTables"] = all(compare_table(a, b, name) for name in tables - known)
    return checks


def compare(before,after,*,versions=None):
    first,second = map(check_path,(before,after))
    if first.samefile(second):
        raise ValueError
    with closing(connect(first)) as a, closing(connect(second)) as b:
        av,bv = version(a),version(b)
        if versions is not None:
            release_target.check_versions(*versions, same_schema=av == bv)
        if av == bv == 46:
            if versions is None:
                raise ValueError
            checks = same_schema_checks(a, b)
            return dict(before=av, after=bv, checks=checks, ok=all(checks.values()))
        if av not in (39,40,41,42,43,44,45) or bv not in (41,42,43,44,45,46) or bv<=av:
            raise ValueError
        checks = {t:compare_table(a,b,t) for t in TABLES}
        checks.update({t:compare_table(a,b,t,av==39) for t in SOURCES})
        checks["account"] = equal(a.execute("SELECT id FROM github_accounts"),b.execute("SELECT id FROM github_accounts"))
        if bv >= 45:
            for table in ['reading_sources', 'reading_translations']:
                checks[table] = compare_table(a,b,table,av < 45)
        if bv >= 44:
            checks["ai_spend_requests"] = compare_table(a,b,"ai_spend_requests",av < 44)
        if bv >= 46:
            for table in ['discover_channels', 'discover_channel_snapshots']:
                checks[table] = compare_table(a,b,table,av < 46)
        if av >= 43:
            checks["local_project_urls"] = compare_table(a,b,"local_project_urls")
        if av >= 42:
            for table in ("local_captures","local_receipts","local_targets","local_origins"):
                checks[table] = compare_table(a,b,table)
        if av >= 41:
            for table in ("repository_renames", "capture_star_imports"):
                checks[table] = compare_table(a,b,table)
            return dict(before=av,after=bv,checks=checks,ok=all(checks.values()))
        checks["renames"] = equal(a.execute("""
            SELECT j.idempotency_key,j.account_id,r.key,r.value FROM jobs j,json_each(j.payload_json,'$.released') r
            WHERE j.idempotency_key GLOB 'stars-rename:v1:*' ORDER BY 1,2,3"""),
            b.execute("SELECT receipt_id,account_id,repo_id,old_name FROM repository_renames ORDER BY 1,2,3"))
        def valid(row):
            key,account,number,status,star,kept=row
            suffix=key.removeprefix(account+":")
            stable = (suffix!=key and 0<len(suffix)<=20 and suffix.isascii() and suffix.isdecimal()
                      and not suffix.startswith("0") and int(suffix)<2**64)
            imported=key.lower().startswith("imported:")
            return (number==(suffix if stable else None) and star==int(status=="active" and not imported)
                    and kept==int(status=="active" and imported))
        checks["identity"] = all(map(valid,b.execute("""
            SELECT id,account_id,github_repository_id,sync_status,github_starred,retained_locally FROM repositories""")))
        return dict(before=av,after=bv,checks=checks,ok=all(checks.values()))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--isolated-before",required=True)
    parser.add_argument("--isolated-after",required=True)
    parser.add_argument("--recovery-commit", help="同为 046 时须与候选提交一并指定完整 SHA")
    parser.add_argument("--candidate-commit")
    args=parser.parse_args()
    try:
        pair = None
        versions = None
        if args.recovery_commit is not None or args.candidate_commit is not None:
            pair = release_readiness.validate_pair(args.recovery_commit, args.candidate_commit)
            versions = pair["sourceVersion"], pair["targetVersion"]
        result=compare(args.isolated_before,args.isolated_after,versions=versions)
        if pair:
            if (result["before"], result["after"]) != (int(pair["before"]), int(pair["after"])):
                raise ValueError
            result["pair"] = pair
    except (ValueError, TypeError, AttributeError, KeyError, OSError, RuntimeError,
            subprocess.CalledProcessError, sqlite3.Error):
        result=dict(ok=False,error="只接受单账号独立完整快照，旧版 039–045 须升结构，同为 046 须提供配套升版提交")
    print(json.dumps(result,ensure_ascii=False))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
