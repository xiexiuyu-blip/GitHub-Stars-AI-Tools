"""托管 Mac 不可用时传递本机生成的 046 合成库。绝不从命令行接收库文件或压缩包。"""
import base64
import hashlib
import json
import lzma
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "target/verification/data-016-dispatch"
sys.path.insert(0, str(ROOT / "tools/cards"))
import release_target as target

REPO, BRANCH = target.REPO, target.BRANCH
CASE = "storage::tests::win01_upgrade::exchange::data_016"
# 只识别 046 固定夹具。比较时抹除易变时间戳和本轮标志，原始备份始终逐字节传递。
SIZE = 1_159_168
FIXTURE_SHA = "e1185322867fb2983d7106debac18e0b24a636f038c3f40b2b37c82f15329718"
SOURCE = "local-macos-arm64"
MAC = "macos-arm64"
LIMIT = 65_000


def require(ok):
    if not ok:
        raise ValueError("DATA-01.6 拒绝来源、内容或提交不符的交接")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def pretty(obj):
    return json.dumps(obj, ensure_ascii=False, indent=2).encode()


def validate(header, raw, commit):
    require(len(header) < 1024 and len(raw) == SIZE)
    r = json.loads(header)
    require(isinstance(r, dict) and isinstance(r.get("run"), str) and isinstance(r.get("file"), str))
    require(re.fullmatch(r"[a-f0-9]{40}", commit) and re.fullmatch(r"[1-9][0-9]{18}-1", r["run"]))
    require(re.fullmatch(r"manual-[0-9]{8}-[0-9]{6}\.sqlite3", r["file"]))
    marker = f"已提交 · {MAC} · {commit} · {r['run']}"
    expected = dict(source=MAC, commit=commit, run=r["run"], schema="046", file=r["file"],
                    sha256=sha(raw), walMarker=marker, previousSha256=None)
    require(header == pretty(expected) and raw.count(marker.encode()) == 1)
    fixed = re.sub(rb"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z", b"2000-01-01T00:00:00.000Z", raw)
    require(sha(fixed.replace(marker.encode(), b"<data-016>")) == FIXTURE_SHA)
    return expected


def encode(header, raw, commit):
    validate(header, raw, commit)
    compressed = lzma.compress(header + b"\n\n" + raw, preset=6)
    packet = sha(compressed) + "." + base64.b64encode(compressed).decode()
    require(len(packet) <= LIMIT)
    return packet


def decode(packet, commit):
    require(isinstance(packet, str) and 0 < len(packet) <= LIMIT)
    digest, payload = packet.split(".", 1)
    compressed = base64.b64decode(payload, validate=True)
    require(sha(compressed) == digest and base64.b64encode(compressed).decode() == payload)
    reader = lzma.LZMADecompressor(format=lzma.FORMAT_XZ, memlimit=16 << 20)
    data = reader.decompress(compressed, max_length=SIZE + 1024)
    require(reader.eof and not reader.unused_data)
    header, raw = data.split(b"\n\n", 1)
    r = validate(header, raw, commit)
    transfer = dict(source=SOURCE, sourceRun=r["run"], commit=commit,
                    packetSha256=sha(packet.encode()), backupSha256=r["sha256"])
    return {"receipt.json": header, r["file"]: raw}, transfer


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def native(directory, commit, stage, origin):
    from offline_runtime import offline_cargo_env
    manifest = ROOT / "apps/desktop/src-tauri/Cargo.toml"
    clean = {key: os.environ[key] for key in ("PATH", "HOME")}
    env = offline_cargo_env(clean, manifest)
    env.update(FSL_DATA016_STAGE=stage, FSL_DATA016_COMMIT=commit,
               FSL_DATA016_DIR=str(directory), FSL_DATA016_RUN=origin)
    cmd = [sys.executable, "-B", "tools/cards/rust_scratch.py", "cargo", "test", "--offline",
           "--locked", "--lib", "--manifest-path", str(manifest), CASE, "--", "--exact",
           "--nocapture", "--test-threads=1"]
    log = subprocess.check_output(cmd, env=env, cwd=ROOT, text=True)
    require("test result: ok. 1 passed; 0 failed;" in log and git("rev-parse", "HEAD") == commit)
    print(log, file=sys.stderr)


def same(path, data):
    require(path.is_file() and not path.is_symlink() and path.read_bytes() == data)


def mac(mode, commit, bridge):
    require(platform.system() == "Darwin" and platform.machine() == "arm64")
    target.candidate(ROOT, git("branch", "--show-current"))
    require(not git("status", "--porcelain"))
    if mode == "export":
        origin = f"{time.time_ns()}-1"
        folder = OUT / origin
        folder.mkdir(parents=True, exist_ok=False)
        native(folder, commit, "mac-export", origin)
        db, = (folder / MAC).glob("manual-*.sqlite3")
        receipt = folder / MAC / "receipt.json"
        require(not db.is_symlink() and not receipt.is_symlink())
        packet = encode(receipt.read_bytes(), db.read_bytes(), commit)
        files, info = decode(packet, commit)
        require(info["sourceRun"] == origin and db.name in files)
        (folder / "export.json").write_bytes(pretty(info))
        print(json.dumps(info), file=sys.stderr)
        print(json.dumps(dict(ref=BRANCH, inputs={"mac_packet": packet})))
        return

    # 直接核对原始本机导出、Ubuntu 接收的附件及 Windows 证据内的输入，再运行原生反向恢复。
    require(re.fullmatch(r"[1-9][0-9]*-[1-9][0-9]*", bridge))
    returned = OUT / "returned" / bridge
    original = returned / MAC
    data = returned / "windows" / "data-016"
    wire = (original / "transfer.json").read_bytes()
    info = json.loads(wire)
    require(re.fullmatch(r"[1-9][0-9]{18}-1", info["sourceRun"]))
    local = OUT / info["sourceRun"]
    expected = json.loads((local / "export.json").read_bytes())
    require(expected["commit"] == commit and wire == pretty(dict(expected, bridgeRun=bridge)))
    same(data / MAC / "transfer.json", wire)
    db, = (local / MAC).glob("manual-*.sqlite3")
    r = validate((local / MAC / "receipt.json").read_bytes(), db.read_bytes(), commit)
    require(r["run"] == info["sourceRun"] and r["sha256"] == info["backupSha256"])
    for name in (r["file"], "receipt.json"):
        raw = (local / MAC / name).read_bytes()
        same(original / name, raw)
        same(data / MAC / name, raw)
    native(data, commit, "mac-restore", r["run"])


def authorized(env, commit, receiver):
    target.workflow(env, commit)
    target.candidate(ROOT, env["GITHUB_REF"].removeprefix("refs/heads/"))
    owner = REPO.split("/")[0]
    expected = dict(GITHUB_REPOSITORY=REPO, GITHUB_REF="refs/heads/" + BRANCH,
                    GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_SHA=commit,
                    GITHUB_ACTOR=owner, GITHUB_TRIGGERING_ACTOR=owner,
                    RUNNER_OS="Linux" if receiver else "Windows", RUNNER_ARCH="X64",
                    RUNNER_ENVIRONMENT="github-hosted", GITHUB_ACTIONS="true")
    require(all(env.get(key) == value for key, value in expected.items()))


def relay(mode, commit):
    receiver = mode == "receive"
    env = os.environ
    authorized(env, commit, receiver)
    packet = json.loads(Path(env["GITHUB_EVENT_PATH"]).read_bytes())["inputs"]["mac_packet"]
    files, info = decode(packet, commit)
    bridge = (env["GITHUB_RUN_ID"] + "-" + env["GITHUB_RUN_ATTEMPT"] if receiver
              else env["FSL_MAC_EXPORT_RUN"])
    require(re.fullmatch(r"[1-9][0-9]*-[1-9][0-9]*", bridge)
            and bridge.split("-")[0] == env["GITHUB_RUN_ID"])
    files["transfer.json"] = pretty(dict(info, bridgeRun=bridge))
    if receiver:
        directory = ROOT / "target/verification/data-016" / MAC
        directory.mkdir(parents=True, exist_ok=False)
        for name, data in files.items():
            (directory / name).write_bytes(data)
        with open(env["GITHUB_OUTPUT"], "a", encoding="utf8") as out:
            print("run=" + bridge, file=out)
        print(files["transfer.json"].decode())
    else:
        directory = ROOT / "target/verification/win-01/work/packaging/evidence/data-016" / MAC
        for name, data in files.items():
            same(directory / name, data)
        print(info["sourceRun"])


if __name__ == "__main__":
    try:
        action = sys.argv[1]
        require(action in ("export", "receive", "bind", "restore")
                and len(sys.argv) == (3 if action == "restore" else 2))
        head = git("rev-parse", "HEAD")
        if action in ("export", "restore"):
            mac(action, head, sys.argv[-1])
        else:
            relay(action, head)
    except (ValueError, KeyError, TypeError, IndexError, OSError, lzma.LZMAError):
        raise SystemExit("DATA-01.6 仅允许当前源码生成的本机 046 合成备份。") from None
