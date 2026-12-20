"""ARCH-03.2 契约回归。基线必须显式存在，禁止在分支上用 HEAD 自比。"""

import json
import os
from pathlib import Path
import re
import subprocess
import unittest

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python 3.10 fallback is not needed in CI
    tomllib = None

ROOT = Path(__file__).resolve().parents[2]
APP = ROOT / "apps/desktop/src-tauri"
BASELINE = os.environ.get("ARCH03_BASELINE_SHA", "origin/main")


def git_show(revision: str, path: str) -> str:
    try:
        return subprocess.check_output(
            ["git", "show", f"{revision}:{path}"], cwd=ROOT, text=True, stderr=subprocess.PIPE
        )
    except subprocess.CalledProcessError as error:
        raise RuntimeError(
            f"ARCH-03 baseline unavailable: {revision!r} cannot read {path}"
        ) from error


def ensure_baseline(revision: str = BASELINE) -> None:
    try:
        subprocess.check_call(
            ["git", "rev-parse", "--verify", f"{revision}^{{commit}}"],
            cwd=ROOT,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"ARCH-03 baseline unavailable: {revision!r}") from error


def registration(rust: str) -> list[str]:
    run = rust.split("pub fn run() {", 1)[1].split("\n}", 1)[0]
    match = re.search(r"generate_handler!\s*\[([^]]*)\]", run, re.S)
    if not match:
        raise RuntimeError("ARCH-03 command registration not found")
    return [item.strip().split("::")[-1] for item in match.group(1).split(",") if item.strip()]


def event_constants(rust: str) -> set[str]:
    return set(
        re.findall(
            r"(?:pub\s+)?const\s+(\w*EVENT\w*)\s*:\s*&str\s*=\s*\"([^\"]+)\"",
            rust,
        )
    )


def manifest(path_text: str) -> object:
    return json.loads(path_text)


class Arch03ContractTests(unittest.TestCase):
    def test_baseline_is_available_and_explicit(self):
        ensure_baseline()
        self.assertNotEqual(BASELINE, "HEAD")

    def test_registration_acl_manifest_and_events_match_baseline(self):
        ensure_baseline()
        paths = [
            "apps/desktop/src-tauri/src/lib.rs",
            "apps/desktop/src-tauri/permissions/gsat-commands.toml",
            "apps/desktop/src-tauri/gen/schemas/acl-manifests.json",
            "apps/desktop/src-tauri/gen/schemas/capabilities.json",
        ]
        current = {
            path: (ROOT / path).read_text(encoding="utf-8") for path in paths
        }
        baseline = {path: git_show(BASELINE, path) for path in paths}
        self.assertEqual(registration(current[paths[0]]), registration(baseline[paths[0]]))
        self.assertEqual(
            current[paths[1]].replace("\r\n", "\n"), baseline[paths[1]].replace("\r\n", "\n")
        )
        self.assertEqual(manifest(current[paths[2]]), manifest(baseline[paths[2]]))
        self.assertEqual(manifest(current[paths[3]]), manifest(baseline[paths[3]]))
        self.assertEqual(event_constants(current[paths[0]]), event_constants(baseline[paths[0]]))

    def test_missing_baseline_fails_clearly(self):
        with self.assertRaisesRegex(RuntimeError, "baseline unavailable"):
            ensure_baseline("arch03-missing-baseline")


if __name__ == "__main__":
    unittest.main()
