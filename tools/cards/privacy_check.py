"""核对 Git 暂存区或待送审提交。报告只含规则、文件、行号。"""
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
    r'''access[_-]?key|private[_-]?key|secret|(?P<authorization>authorization))(?P<key_end>["']?)\s*(?P<separator>[:=])\s*'''
    r'''(?:["'](?P<quoted>[^"'\r\n]+)["']|(?P<bare>[A-Za-z0-9+/_.-]{8,})(?![A-Za-z0-9+/_.-]|\s*\())''', re.I
)
AUTH_SCHEME = r"(?:Bearer|Basic|token)"
AUTH_VALUE_PREFIX = re.compile(rf"^{AUTH_SCHEME}(?:[ \t]+|$)", re.I)
AUTH_HEADER = re.compile(
    rf'''\bAuthorization["']?[ \t]*:[ \t]*["']?(?P<scheme>{AUTH_SCHEME})[ \t]+'''
    r'''(?P<value>[A-Za-z0-9._~+/-]+={0,2})(?![A-Za-z0-9._~+/=-])''', re.I
)
CONCATENATED_LABEL = re.compile(r"""\?\s*[\w.]+(?:\(\w+\))?\s*\+\s*(["'])[^"'\\]*$""")
CODE_BINDING = re.compile(r"\b(?:let(?:\s+mut)?|const|var)\s*$")
FIELD_REFERENCE = re.compile(r"[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)+")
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
    value = re.sub(r"(?i)^Bearer[ \t]+", "", value, count=1)
    if value.lower().startswith(("fixture-", "fake-", "sample-", "example-", "mock-", "dummy-", "test-")):
        return True
    if value.lower() in {"changeme", "placeholder", "redacted", "your_api_key", "your_token", "your_access_token",
                         "your_api_token", "example_token", "token_here", "synthetic_only"}:
        return True
    return value.startswith(("$", r"\$", "<", "{", "**"))


def assigned_literals(line, *, test_source=False):
    for match in ASSIGNMENT.finditer(line):
        if match["key_end"] and match["separator"] == ":":
            # 三元表达式拼接的字符串在此结束；冒号属于条件分支，而不是配置键。
            label = CONCATENATED_LABEL.search(line, 0, match.start())
            if label and label[1] == match["key_end"]:
                continue
        # 只豁免代码声明里的未加引号字段引用。配置赋值里的点号可以是令牌内容。
        if (match["bare"] and FIELD_REFERENCE.fullmatch(match["bare"])
                and CODE_BINDING.search(line[:match.start()])):
            continue
        value = match["quoted"] or match["bare"]
        # 测试中常用单字母表示「已填」以及无后缀的 fixture。仅识别 API Key
        # 字段的完整占位值，不能豁免整行、通用密码、Authorization 或其他文件。
        if (test_source and match["quoted"] in {"k", "fixture"}
                and re.match(r"""["']?api[_-]?key\b""", match[0], re.I)):
            continue
        if match["authorization"]:
            value = AUTH_VALUE_PREFIX.sub("", value.strip(), count=1)
            if not value:
                continue
        yield value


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
    test_source = path.endswith((".test.ts", ".test.tsx")) or (
        path.endswith(".rs") and "tests" in Path(path).parts)
    if (PRIVATE_KEY.search(line) or any(not placeholder(m[0]) for m in KEY_FORMAT.finditer(line))
            or any(not placeholder(m["value"]) and
                   (m["scheme"].lower() != "bearer" or len(m["value"].rstrip("=")) >= 8)
                   for m in AUTH_HEADER.finditer(line))
            or any(not placeholder(v) for v in assigned_literals(line, test_source=test_source))
            or any(not example_domain(m[1]) for m in CREDENTIAL_URL.finditer(line))):
        yield "credential-literal"
    if LOCAL_HOST.search(line) or any(
        all(int(part) < 256 for part in m[0].split(".")) for m in TAILNET_IP.finditer(line)
    ):
        yield "local-network-identifier"


def git(*args):
    return subprocess.check_output(["git", "--no-optional-locks", "--no-replace-objects", *args],
                                   stderr=subprocess.DEVNULL)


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


def diff_findings(*diff_args):
    diff = ["diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--no-color", *diff_args]
    names = git(*diff, "--name-only", "-z", "--diff-filter=ACMRT", "--").split(b"\0")
    for raw in filter(None, names):
        path = raw.decode("utf-8", errors="replace")
        if Path(path).suffix.lower() in IMAGE_SUFFIX:
            yield ("review-image", path, 0)
        patch = git(*diff, "--patch", "--unified=0", "--", f":(literal){path}").decode("utf-8", errors="replace")
        for number, line in added_lines(patch):
            for rule in rules(path, line):
                yield (rule, path, number)


def range_findings(base_ref, use_merge_base):
    if not base_ref or git("rev-parse", "--is-shallow-repository").strip() != b"false":
        raise ValueError
    base = git("rev-parse", "--verify", "--end-of-options", f"{base_ref}^{{commit}}").decode().strip()
    head = git("rev-parse", "--verify", "HEAD^{commit}").decode().strip()
    common = git("merge-base", base, head).decode().strip()
    final_base = common if use_merge_base else base
    findings = set(diff_findings(final_base, head))
    for row in git("rev-list", "--parents", f"{base}..{head}").decode().splitlines():
        commit, *parents = row.split()
        if not parents:
            raise ValueError
        added = set(diff_findings(parents[0], commit))
        # 合并中只新增于某一个父差异的行来自另一侧，交集才是本次合并的新内容。
        for parent in parents[1:]:
            if not added:
                break
            added.intersection_update(diff_findings(parent, commit))
        findings.update(added)
    return findings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--staged", action="store_true", help="核对暂存区相对 HEAD 的新增内容")
    group.add_argument("--base", help="核对基线未包含的所有可达提交及最终差异")
    parser.add_argument("--merge-base", action="store_true",
                        help="仅用于 --base，从共同祖先比较最终差异，逐提交范围仍排除基线的全部祖先")
    args = parser.parse_args()
    try:
        if args.staged:
            if args.merge_base:
                raise ValueError
            findings = set(diff_findings("--cached"))
        else:
            findings = range_findings(args.base, args.merge_base)
        for rule, path, number in sorted(findings, key=lambda f: (f[1], f[2], f[0])):
            report(rule, path, number)
        return int(any(rule != "review-image" for rule, _, _ in findings))
    except (OSError, ValueError, subprocess.CalledProcessError):
        report("git-scan-failed", ".", 0)
        return 2


if __name__ == "__main__":
    sys.exit(main())
