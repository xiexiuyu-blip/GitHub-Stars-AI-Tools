"""ARCH-03.2 进程内联网门禁。只检查正式 Rust 代码，不执行网络请求。"""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "apps/desktop/src-tauri/src"


def production_text(path: Path) -> str:
    text = path.read_text(encoding="utf-8")
    match = re.search(r"\n#\[cfg\(test\)\]\s*\nmod tests\s*\{", text)
    return text[: match.start()] if match else text


class InProcessHttpTests(unittest.TestCase):
    def test_formal_fetchers_use_reqwest_and_do_not_spawn_curl(self):
        paths = [SRC / "inbox_fetch.rs", SRC / "rankings_live.rs", SRC / "web_fetch.rs"]
        for path in paths:
            text = production_text(path)
            with self.subTest(path=path.name):
                self.assertNotIn('Command::new("curl")', text)
                self.assertNotIn("Command::new(curl_program())", text)
                self.assertNotIn("std::process::Command", text)
                self.assertIn("reqwest", text)

    def test_inbox_transport_keeps_ssrf_and_redirect_gates(self):
        text = production_text(SRC / "inbox_fetch.rs")
        for marker in (
            "fetch_guarded",
            "resolve_short_url_guarded",
            "checked_ip",
            "Policy::none()",
            "MAX_BODY_BYTES + 1",
            "http_head_pinned",
        ):
            self.assertIn(marker, text)

    def test_rankings_transport_keeps_status_timeout_and_size_checks(self):
        text = production_text(SRC / "rankings_live.rs")
        for marker in (
            "error.is_timeout()",
            "error.is_connect()",
            "status.is_success()",
            "MAX_RANKING_BODY_BYTES",
            "take(MAX_RANKING_BODY_BYTES + 1)",
        ):
            self.assertIn(marker, text)

    def test_web_fetch_keeps_auth_boundary_and_error_classification(self):
        text = production_text(SRC / "web_fetch.rs")
        self.assertIn("api.github.com", text)
        self.assertIn("不允许向此地址发送认证信息", text)
        self.assertIn("error.is_timeout()", text)
        self.assertIn("error.is_connect()", text)
        self.assertIn("MAX_BODY_BYTES + 1", text)


if __name__ == "__main__":
    unittest.main()
