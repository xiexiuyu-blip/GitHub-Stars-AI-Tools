"""从 Git 暂存区或提交差异核对公开内容。报告只含规则、文件、行号。"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys


HOME_PATH = re.compile(
    r"/(?:Users|home)/(?P<posix>[\w.-]+)|"
    r"\b[A-Z]:[\\/]+Users[\\/]+(?P<windows>[\w.-]+)", re.I
)
EMAIL = re.compile(r"\b[\w.!%+\-]+@(?:[\w-]+\.)+[A-Za-z]{2,}\b")
PUBLIC_DOMAINS = {"example.com", "example.net", "example.org", "users.noreply.github.com"}
ATTRIBUTION = re.compile(r"^\s*(?:(?://|#|\*|<!--|;)\s*)?(?:SPDX-FileCopyrightText:|Copyright\b)", re.I)
KEY_FORMAT = re.compile(
    r"(?<![\w-])(?:gh[pousr]_[A-Za-z0-9]{24,}|github_pat_[A-Za-z0-9_]{30,}|"
    r"sk-(?:proj-)?[A-Za-z0-9_-]{20,}|(?:AKIA|ASIA)[A-Z0-9]{16})(?![\w-])"
)
PRIVATE_KEY = re.compile(r"-----BEGIN (?:RSA |OPENSSH |EC |DSA |ENCRYPTED )?" r"PRIVATE KEY-----")
ASSIGNMENT = re.compile(
    r'''["']?\b(?:[A-Z0-9]+_)*(?:api[_-]?key|token|password|passwd|client[_-]?secret|'''
    r'''access[_-]?key|private[_-]?key|secret|authorization)["']?\s*[:=]\s*'''
    r'''(?:["'](?P<quoted>[^"'\r\n]+)["']|(?P<bare>[A-Za-z0-9+/_.-]{8,})(?![A-Za-z0-9+/_.-]|\s*\())''', re.I
)
URL_USERNAME = re.compile(r"\b[a-z][a-z0-9+.-]*://[^/@:\s\"']+@(?:[\w-]+\.)+[A-Za-z]{2,}", re.I)
CREDENTIAL_URL = re.compile(r"\b[a-z][a-z0-9+.-]*://[^/@:\s]+:[^/@\s]+@([^/:\s]+)", re.I)
TAILNET_IP = re.compile(r"(?<![\d.])100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d{1,3}\.\d{1,3}(?![\d.])")
LOCAL_HOST = re.compile(r"\b[a-z][a-z0-9-]+M[1-9](?:MAX|PRO|ULTRA)\b", re.I)
IMAGE_SUFFIX = {".avif", ".gif", ".heic", ".ico", ".icns", ".jpeg", ".jpg", ".png", ".svg", ".tif", ".tiff", ".webp"}


def example_domain(domain):
    domain = domain.lower()
    return domain in PUBLIC_DOMAINS or domain.endswith((".example", ".invalid", ".test"))


def placeholder(value):
    value = value.strip()
    if value.lower().startswith(("fixture-", "fake-", "sample-", "example-", "mock-", "dummy-", "test-")):
        return True
    if value.lower() in {"changeme", "placeholder", "redacted", "your_api_key", "your_token"}:
        return True
    return value.startswith(("$", "<", "{", "**")) or (
        value.startswith("Bearer ") and value[7:].startswith(("$", "<", "{", "**"))
    )


def rules(path, line):
    for match in HOME_PATH.finditer(line):
        username = (match["posix"] or match["windows"]).lower()
        hosted_runner = match["posix"] == "runner" and line[match.end():].startswith("/work/")
        if username not in {"fixture-user", "example-user"} and not hosted_runner:
            yield "user-home-path"
            break
    if not ATTRIBUTION.match(line) and path not in {"LICENSE", "NOTICE"}:
        if any(not example_domain(m[0].rsplit("@", 1)[1]) for m in EMAIL.finditer(URL_USERNAME.sub("", line))):
            yield "non-example-email"
    assignments = (m["quoted"] or m["bare"] for m in ASSIGNMENT.finditer(line))
    if (PRIVATE_KEY.search(line) or any(not placeholder(m[0]) for m in KEY_FORMAT.finditer(line))
            or any(not placeholder(v) for v in assignments)
            or any(not example_domain(m[1]) for m in CREDENTIAL_URL.finditer(line))):
        yield "credential-literal"
    if LOCAL_HOST.search(line) or any(
        all(int(part) < 256 for part in m[0].split(".")) for m in TAILNET_IP.finditer(line)
    ):
        yield "local-network-identifier"


def git(*args):
    return subprocess.check_output(["git", "--no-optional-locks", *args], stderr=subprocess.DEVNULL)


def added_lines(patch):
    number = None
    for line in patch.split("\n"):
        if line.startswith("@@ "):
            hunk = re.match(r"@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@", line)
            number = int(hunk[1]) if hunk else None
        elif number is not None and line.startswith("+"):
            yield number, line[1:]
            number += 1
        elif number is not None and line.startswith(" "):
            number += 1


def report(rule, path, number):
    # 即使文件名中含邮箱或令牌，也只输出已遮盖的相对位置。
    path = EMAIL.sub("<email>", path)
    path = KEY_FORMAT.sub("<credential>", path)
    label = json.dumps(path, ensure_ascii=False) if any(ord(c) < 32 for c in path) else path
    print(f"{rule} {label}:{number}")


def check(diff_args):
    diff = ["diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--no-color", *diff_args]
    names = git(*diff, "--name-only", "-z", "--diff-filter=ACMRT", "--").split(b"\0")
    failed = False
    for raw in filter(None, names):
        path = raw.decode("utf-8", errors="replace")
        if Path(path).suffix.lower() in IMAGE_SUFFIX:
            report("review-image", path, 0)
        patch = git(*diff, "--patch", "--unified=0", "--", f":(literal){path}").decode("utf-8", errors="replace")
        for number, line in added_lines(patch):
            for rule in rules(path, line):
                failed = True
                report(rule, path, number)
    return int(failed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--staged", action="store_true", help="核对暂存区相对 HEAD 的新增内容")
    group.add_argument("--base", help="核对基准提交到 HEAD 的新增内容")
    args = parser.parse_args()
    try:
        if args.staged:
            return check(["--cached"])
        base = git("rev-parse", "--verify", "--end-of-options", f"{args.base}^{{commit}}").decode().strip()
        return check([base, "HEAD"])
    except (OSError, subprocess.CalledProcessError):
        report("git-scan-failed", ".", 0)
        return 2


if __name__ == "__main__":
    sys.exit(main())
