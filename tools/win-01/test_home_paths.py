"""目录与网址的合成样本；不使用本机账号、配置或凭据。"""
from pathlib import Path
import tempfile
import unittest

from package_privacy import check


class HomePathTests(unittest.TestCase):
    origin = "https://api.github.com"
    route = "/users/" + "example-user/repos"

    def scan(self, content, prefixes=()):
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "gsat-desktop.exe"
            exe.write_bytes(content)
            return check(exe, prefixes, cargo_exe=True)

    def test_complete_public_api_url_is_not_a_filesystem_path(self):
        url = self.origin + self.route
        for enc in ("utf-8", "utf-16le"):
            for token in (url, '\x00' + url + '\x00', '"' + url + '"'):
                with self.subTest(enc=enc):
                    self.assertEqual(self.scan(token.encode(enc)), 1)

    def test_filesystem_and_ambiguous_matches_fail_without_disclosing_bytes(self):
        url = self.origin + self.route
        cases = (
            ("D:/Users/" + "fixture-user/src/private-file.c", "Windows"),
            ("Q:\\Users\\" + "fixture-user\\.cargo\\registry\\libsqlite3-sys\\private-file.c", "libsqlite3-sys"),
            ("/Users/" + "fixture-user/private-file", "POSIX"),
            ("/home/" + "fixture-user/private-file", "POSIX"),
            (self.route, "未归类"),
            ("file://" + self.route, "网址"),
            ("https://example.invalid" + self.route, "网址"),
            ("x" + url, "网址"),
            (url + "/private-file", "网址"),
            (url + "?local=/home/" + "fixture-user/private-file", "网址"),
        )
        for content, label in cases:
            for enc in ("utf-8", "utf-16le"):
                with self.subTest(label=label, enc=enc):
                    with self.assertRaises(ValueError) as err:
                        self.scan(content.encode(enc))
                    message = str(err.exception)
                    for expected in ("绝对用户目录", label, enc):
                        self.assertIn(expected, message)
                    for private in ("fixture-user", "example-user", "private-file", self.origin):
                        self.assertNotIn(private, message)

    def test_packaged_readonly_markers_keep_their_boundaries(self):
        root = Path(__file__).resolve().parents[2]
        table = (root / "apps/desktop/src-tauri/src/local_api/readonly-path-markers.txt").read_bytes()
        markers = table.splitlines()
        self.assertTrue(markers and all(markers))
        with self.assertRaisesRegex(ValueError, "绝对用户目录"):
            self.scan(b"".join(markers))
        self.assertEqual(self.scan(table), 1)
        with self.assertRaisesRegex(ValueError, "绝对用户目录"):
            self.scan(table + b"/home/" + b"fixture-user/private-file")

    def test_diagnostic_location_does_not_export_the_sample(self):
        import hashlib
        from trace_home import source_locations
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            needle = b"/home/" + b"fixture-user/"
            (root / "sample.rs").write_bytes(b"// example\n" + needle)
            self.assertEqual(source_locations(root, needle), [
                [hashlib.sha256(b"sample.rs").hexdigest()[:16], 2]
            ])

    def test_valid_url_cannot_mask_another_match_or_an_independent_rule(self):
        urls = ('"' + self.origin + self.route + '"\n') * 80
        for enc in ("utf-8", "utf-16le"):
            for bad, label in (
                ("/home/" + "fixture-user/private-file", "绝对用户目录"),
                ("R:\\build-root\\private-file", "构建账号目录"),
                ("win01_039_to_043", "验收夹具"),
            ):
                for text in (urls + bad, bad + "\n" + urls):
                    with self.subTest(label=label, enc=enc), self.assertRaisesRegex(ValueError, label):
                        self.scan(text.encode(enc), [None, r"R:\build-root", None])
