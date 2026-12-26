"""WIN-01 打包契约。只用合成文件；不下载 DLL、不启动桌面端。"""
from contextlib import closing
import json
import re
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TAURI = ROOT / "apps/desktop/src-tauri"
sys.path.insert(0, str(TAURI.parent / "scripts"))


class PackagingTests(unittest.TestCase):
    def test_updater_packages_have_compatible_locked_versions_without_install_endpoints(self):
        import tomllib
        manifest = json.loads((TAURI.parent / "package.json").read_text("utf-8"))
        js = manifest["dependencies"]["@tauri-apps/plugin-updater"]
        lock = tomllib.loads((TAURI / "Cargo.lock").read_text("utf-8"))
        rust, = [p["version"] for p in lock["package"] if p["name"] == "tauri-plugin-updater"]
        self.assertEqual(js.split(".")[:2], rust.split(".")[:2])
        config = json.loads((TAURI / "tauri.conf.json").read_text("utf-8"))
        self.assertEqual(config["plugins"]["updater"]["endpoints"], [])
        self.assertIs(config["bundle"]["createUpdaterArtifacts"], False)

    def test_package_privacy_scans_content_and_rejects_private_payloads(self):
        from package_privacy import check
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "app.exe"
            binary.write_bytes(b"synthetic executable")
            self.assertEqual(check(root, ["/build-fixture"]), 1)
            for content in ("/build-fixture/source".encode("utf-16le"), b"win01_039_to_043",
                            b"win01_039_to_044", "win01_046_reopen".encode("utf-16le")):
                binary.write_bytes(content)
                with self.assertRaises(ValueError):
                    check(root, ["/build-fixture"])
            binary.unlink()
            (root / "private.sqlite3").write_bytes(b"")
            with self.assertRaises(ValueError):
                check(root, [])

    def test_privacy_failure_identifies_the_input_without_logging_private_bytes(self):
        from package_privacy import check
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            exe = root / "gsat-desktop.exe"
            prefix = r"R:\fixture-home"
            tail = r"\.cargo\registry\src\example\libsqlite3-sys-0.0.0\private-filename.c"
            for encoding, sep in (("utf-8", "/"), ("utf-16le", "\\")):
                exe.write_bytes((prefix + tail).replace("\\", sep).encode(encoding))
                for path, options in ((root, {}), (exe, {"cargo_exe": True})):
                    with self.assertRaises(ValueError) as err:
                        check(path, [None, prefix, None], **options)
                    message = str(err.exception)
                    for label in ("主程序", "构建账号目录", "libsqlite3-sys"):
                        self.assertIn(label, message)
                    for private in ("fixture-home", "private-filename", tmp):
                        self.assertNotIn(private, message)
            exe.unlink()
            (root / "private-filename").write_bytes(b"win01_039_to_043")
            with self.assertRaisesRegex(ValueError, "验收夹具") as err:
                check(root, [])
            self.assertNotIn("private-filename", str(err.exception))

    def test_privacy_cli_identifies_input_index_without_echoing_paths(self):
        import subprocess
        with tempfile.TemporaryDirectory() as tmp:
            first, second = (Path(tmp) / name for name in ("extract", "dist"))
            for directory in (first, second):
                directory.mkdir()
                (directory / "private-filename").write_bytes(b"clean")
            cmd = [sys.executable, "-B", HERE / "package_privacy.py", first, second]
            clean = subprocess.run(cmd, capture_output=True, check=True)
            self.assertEqual(json.loads(clean.stdout), {"scannedFiles": [1, 1], "hits": 0})
            for i, directory in enumerate((first, second), 1):
                item = directory / "private-filename"
                item.write_bytes(b"win01_039_to_043")
                denied = subprocess.run(cmd, capture_output=True, encoding="utf-8")
                self.assertNotEqual(denied.returncode, 0)
                self.assertIn(f"输入 {i}", denied.stderr)
                self.assertIn("验收夹具", denied.stderr)
                for private in (tmp, "private-filename", "win01_039_to_043", "Traceback"):
                    self.assertNotIn(private, denied.stderr + denied.stdout)
                item.write_bytes(b"clean")

    def test_aws_lc_native_file_macro_is_remapped_before_linking(self):
        import os
        import subprocess
        from package_privacy import check
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            profile = base / "build account"
            source = profile / ".cargo/registry/src/example/aws-lc-sys-0.42.0/fixture.c"
            source.parent.mkdir(parents=True)
            source.write_text('const char *error_source(void) { return __FILE__; }\n', encoding="ascii")
            output = base / "objects"
            output.mkdir()
            obj = output / "fixture.obj"
            cc = ["clang-cl"] if os.name == "nt" else ["clang", "--driver-mode=cl"]
            cmd = [*cc, "--target=x86_64-pc-windows-msvc", "/nologo", "/WX", "/c", f"/Tc{source}", f"/Fo{obj}"]
            self.assertEqual(subprocess.run(cmd, cwd=base, capture_output=True).returncode, 0,
                             "未编译未映射的对照样本")
            with self.assertRaisesRegex(ValueError, "构建账号目录.*aws-lc-sys"):
                check(output, [None, str(profile), None])
            from native_paths import write_response
            rsp = base / "win01-aws-lc.rsp"
            write_response(rsp, profile)
            obj.unlink()
            self.assertEqual(subprocess.run([*cmd, f"@{rsp}"], cwd=base, capture_output=True).returncode, 0,
                             "未编译应用隐私映射的样本")
            self.assertEqual(check(output, [None, str(profile), None]), 1)
            self.assertIn(b"/build-user/.cargo/registry/src/example/aws-lc-sys-0.42.0/fixture.c",
                          obj.read_bytes().replace(b"\\", b"/"))

    def test_branch_only_readonly_actions_and_isolated_smoke(self):
        workflow = (ROOT / ".github/workflows/win-01.yml").read_text("utf-8")
        self.assertIn("feat/win-01-windows-x64", workflow)
        self.assertIn("contents: read", workflow)
        self.assertIn("persist-credentials: false", workflow)
        self.assertIn("windows-2022", workflow)
        self.assertIn("build.ps1", workflow)
        self.assertIn("smoke.ps1", workflow)
        self.assertIn("if: always()", workflow)
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("github.ref == 'refs/heads/main' && github.event_name == 'workflow_dispatch'", workflow)
        candidate_step = workflow.split("- name: Retain isolated candidate", 1)[1].split("- name:", 1)[0]
        self.assertNotIn("!cancelled()", candidate_step)
        self.assertIn("if: success()", candidate_step)
        for forbidden in ("pull_request_target", "secrets.", "gh release", "contents: write"):
            self.assertNotIn(forbidden, workflow)

    def test_workflow_and_installer_agree_on_exact_candidate_ref(self):
        from installer_identity import RELEASE_REF, VERIFY_REF
        workflow = (ROOT / ".github/workflows/win-01.yml").read_text("utf-8")
        trigger, jobs = workflow.split("jobs:", 1)
        branches = re.search(r"push:\s+branches:\s*\[([^\]]+)\]", trigger)
        self.assertIsNotNone(branches)
        self.assertCountEqual([item.strip() for item in branches[1].split(",")],
                              [ref.removeprefix("refs/heads/") for ref in (RELEASE_REF, VERIFY_REF)])
        mac, win = jobs.split("  windows-x64:", 1)
        official = f"github.ref == '{RELEASE_REF}'"
        owner = "github.repository == 'xiexiuyu-blip/GitHub-Stars-AI-Tools'"
        self.assertIn(f"if: {owner} && {official}", mac.split("steps:", 1)[0])
        win_guard = win.split("steps:", 1)[0]
        self.assertIn(owner, win_guard)
        self.assertCountEqual(re.findall(r"github\.ref == '([^']+)'", win_guard),
                              [RELEASE_REF, VERIFY_REF, "refs/heads/main"])
        download = win.split("uses: actions/download-artifact@", 1)[0].rsplit("- name:", 1)[1]
        self.assertIn(f"{official} && needs.mac_export.result == 'success'", download)
        artifact = win.split("- name: Retain isolated candidate", 1)[1].split("- name:", 1)[0]
        self.assertIn(f"{official} && 'candidate' || 'verify'", artifact)

    def test_nsis_offline_current_user_resources_and_guard(self):
        config = json.loads((TAURI / "tauri.windows.conf.json").read_text("utf-8"))
        bundle = config["bundle"]
        self.assertNotIn("version", config)
        self.assertEqual(["nsis"], bundle["targets"])
        self.assertEqual("offlineInstaller", bundle["windows"]["webviewInstallMode"]["type"])
        nsis = bundle["windows"]["nsis"]
        self.assertEqual("currentUser", nsis["installMode"])
        hooks = (TAURI / nsis["installerHooks"]).read_text("utf-8")
        self.assertIn("NSIS_HOOK_POSTINSTALL", hooks)
        self.assertIn("$INSTDIR", hooks)
        self.assertNotRegex(hooks, r"(?i)RMDir|\$APPDATA|\$LOCALAPPDATA")
        self.assertEqual("zvec_c_api.dll", bundle["resources"]["runtime/zvec_c_api.dll"])
        self.assertEqual(".", bundle["resources"]["runtime/win-x64"])
        self.assertIn("windows_runtime.py", config["build"]["beforeBundleCommand"])

    def test_nsis_manifest_binds_the_bundled_exe_and_the_unchanged_cargo_input(self):
        import hashlib
        import os
        from unittest.mock import patch
        from windows_runtime import EXE, MANIFEST, TARGET, ZVEC, bundle
        marker = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
        nsis = b"__TAURI_BUNDLE_TYPE_VAR_NSS"
        before = b"MZ\0" + nsis + b"\0app\0" + marker + b"\0end"
        shipped = b"MZ\0" + nsis + b"\0app\0" + nsis + b"\0end"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage = root / "runtime/win-x64"
            exe = root / TARGET / "release" / EXE
            stage.mkdir(parents=True)
            exe.parent.mkdir(parents=True)
            exe.write_bytes(before)
            (stage.parent / ZVEC).write_bytes(marker)
            graph = {EXE: [ZVEC], ZVEC: []}
            with patch.dict(os.environ, CARGO_TARGET_DIR=tmp, FSL_WIN01_CARGO_RECEIPT=""), \
                    patch("windows_runtime.static_ort", return_value={"linkage": "static"}), \
                    patch("windows_runtime.vs_tools", return_value=(None, {}, "fixture")), \
                    patch("windows_runtime.import_closure", return_value=(graph, set(), set())), \
                    patch("windows_runtime.validate_sources"):
                bundle(stage)
                files = {v["name"]: v for v in json.loads((stage / MANIFEST).read_bytes())["files"]}
                self.assertEqual(files[EXE]["sha256"], hashlib.sha256(shipped).hexdigest())
                self.assertEqual(files[EXE]["cargoSha256"], hashlib.sha256(before).hexdigest())
                self.assertEqual(exe.read_bytes(), before)
                self.assertEqual(files[ZVEC]["sha256"], hashlib.sha256(marker).hexdigest())
                for invalid in (b"no marker", before + marker):
                    exe.write_bytes(invalid)
                    with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "类型标记"):
                        bundle(stage)

    def test_proxy_requires_program_scoped_all_address_fence_before_changing_hkcu(self):
        script = (HERE / "system-proxy.ps1").read_text("utf-8").replace("`\n", " ")
        rule, = [line for line in script.splitlines() if line.startswith("New-NetFirewallRule ")]
        for token in ("-Program $exe", "-Profile Any", "-Direction Outbound", "-Action Block", "-RemoteAddress Any"):
            self.assertIn(token, rule)
        self.assertLess(script.index("Get-NetFirewallAddressFilter"), script.index("OpenSubKey"))
        self.assertLess(script.index("Get-NetFirewallApplicationFilter"), script.index("OpenSubKey"))
        self.assertIn("Remove-NetFirewallRule -Name $block", script)

    def test_dependency_closure_covers_transitive_delay_and_os_contract(self):
        from windows_runtime import import_closure, parse_dependents
        lines = ("  Image has the following dependencies:\r\n    KERNEL32.dll\r\n"
                 "  Image has the following delay load dependencies:\r\n    MSVCP140.dll\r\n"
                 "  Summary\r\n")
        self.assertEqual(["kernel32.dll", "msvcp140.dll"], parse_dependents(lines))
        imports = {"gsat-desktop.exe": ["zvec_c_api.dll", "kernel32.dll"],
                   "zvec_c_api.dll": ["msvcp140.dll"],
                   "msvcp140.dll": ["vcruntime140_1.dll", "api-ms-win-crt-heap-l1-1-0.dll"],
                   "vcruntime140_1.dll": ["kernel32.dll"]}
        graph, vc, os_names = import_closure(imports.__getitem__, set(imports) - {"gsat-desktop.exe", "zvec_c_api.dll"})
        self.assertEqual(set(imports), set(graph))
        self.assertEqual({"msvcp140.dll", "vcruntime140_1.dll"}, vc)
        self.assertEqual({"kernel32.dll", "api-ms-win-crt-heap-l1-1-0.dll"}, os_names)

    def test_missing_vc_must_not_fall_back_to_runner_and_dynamic_ort_is_not_static(self):
        from windows_runtime import import_closure
        for missing in ("vcruntime140_1.dll", "onnxruntime.dll"):
            with self.subTest(missing=missing), self.assertRaisesRegex(ValueError, missing):
                import_closure(lambda n: ["zvec_c_api.dll", missing] if n.endswith(".exe") else [], set())

    def test_vc_signature_uses_build_shell_and_propagates_validation_failure(self):
        import os
        from unittest.mock import patch
        from windows_runtime import validate_sources
        shell = str(Path("fixture") / "PowerShell" / "7" / "pwsh.exe")
        with patch.dict(os.environ, {"FSL_WIN01_PWSH": shell}), \
                patch("windows_runtime.command", side_effect=RuntimeError("rejected")) as invoke:
            with self.assertRaisesRegex(RuntimeError, "rejected"):
                validate_sources({"kernel32.dll"}, [Path("redist") / "vcruntime140.dll"])
        invoke.assert_called_once()
        args, payload = invoke.call_args.args
        self.assertEqual(args[0], shell)
        self.assertIn("Microsoft.PowerShell.Security.psd1", args[-1])
        self.assertIn("Get-AuthenticodeSignature", args[-1])
        self.assertIn("$sig.Status -ne 'Valid'", args[-1])
        self.assertIn("O=Microsoft Corporation", args[-1])
        self.assertEqual(json.loads(payload)["system"], ["kernel32.dll"])
        build = (HERE / "build.ps1").read_text("utf-8")
        self.assertIn("Join-Path $PSHOME 'pwsh.exe'", build)

    def test_static_ort_requires_positive_link_record_and_locked_x64_distribution(self):
        from windows_runtime import ORT_DIST, TARGET, static_ort
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            root = Path(tmp)
            record = root / "build" / "ort-sys-fixture" / "output"
            record.parent.mkdir(parents=True)
            libdir = root / TARGET / ORT_DIST
            libdir.mkdir(parents=True)
            (libdir / "onnxruntime.lib").write_bytes(b"!<arch>\nfixture")
            def write(link, directory):
                record.write_text(f"cargo:rustc-link-search=native={directory}\ncargo:rustc-link-lib={link}\n", encoding="utf-8")
            write("onnxruntime", libdir)
            with self.assertRaises(ValueError):
                static_ort(root / "build")
            write("static=onnxruntime", root / "other")
            with self.assertRaises(ValueError):
                static_ort(root / "build")
            write("static=onnxruntime", libdir)
            info = static_ort(root / "build")
            self.assertEqual("static", info["linkage"])
            self.assertEqual(ORT_DIST, info["archiveSha256"])
            self.assertRegex(info["librarySha256"], r"^[0-9a-f]{64}$")
            self.assertNotIn(tmp, json.dumps(info))

    def test_cargo_receipt_binds_the_actual_binary_and_static_link_input(self):
        from windows_runtime import EXE, ORT_DIST, TARGET, cargo_ort, digest
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            exe = root / TARGET / "release" / EXE
            exe.parent.mkdir(parents=True)
            exe.write_bytes(b"this build")
            library = root / "cache" / TARGET / ORT_DIST / "onnxruntime.lib"
            library.parent.mkdir(parents=True)
            library.write_bytes(b"!<arch>\nfixture")
            record = root / "build.jsonl"
            ort = {"reason": "build-script-executed",
                   "package_id": "registry+https://github.com/rust-lang/crates.io-index#ort-sys@2.0.0-rc.12",
                   "linked_libs": ["static=onnxruntime"], "linked_paths": [f"native={library.parent}"]}
            binary = {"reason": "compiler-artifact", "target": {"kind": ["bin"], "name": "gsat-desktop"},
                      "executable": str(exe)}
            finished = {"reason": "build-finished", "success": True}
            seal = {"reason": "win01-executable", "sha256": digest(exe)}
            def write(*rows):
                record.write_text("frontend build complete\n" + "".join(json.dumps(r) + "\n" for r in rows),
                                  encoding="utf-8")
            write(ort, binary, finished, seal)
            self.assertEqual(cargo_ort(record, exe)["librarySha256"], digest(library))
            for rows in (
                (binary, finished, seal),
                (ort, ort, binary, finished, seal),
                (dict(ort, package_id="path+file:///fixture#ort-sys@2.0.0-rc.12"), binary, finished, seal),
                (dict(ort, linked_libs=["onnxruntime"]), binary, finished, seal),
                (dict(ort, linked_paths=[f"native={root}"]), binary, finished, seal),
                (ort, dict(binary, executable=str(root / EXE)), finished, seal),
                (ort, binary, dict(finished, success=False), seal),
                (ort, binary, finished),
            ):
                write(*rows)
                with self.subTest(rows=rows), self.assertRaises(ValueError):
                    cargo_ort(record, exe)
            write(ort, binary, finished, seal)
            exe.write_bytes(b"another build")
            with self.assertRaises(ValueError):
                cargo_ort(record, exe)

    def test_native_probes_share_the_release_lib_test_artifact(self):
        common = (HERE / "common.ps1").read_text("utf-8")
        for token in ("--no-run", "--release", "--lib", "--message-format=json-render-diagnostics",
                      "compiler-artifact", "profile.test", "gsat_desktop_lib"):
            self.assertIn(token, common)
        rust = (HERE / "rust-tests.ps1").read_text("utf-8")
        for leaf in ("windows_control_acl_and_locked_replacement",
                     "windows_reopening_legacy_control_protects_its_actual_dacl",
                     "windows_staging_acl_is_private_before_writing_any_bytes",
                     "readonly_windows_paths_are_absent_from_results_and_counts"):
            self.assertIn("::win01_" + leaf, rust)
        self.assertIn("--exact", rust)
        for name in ("credential-smoke.ps1", "rust-tests.ps1", "system-proxy.ps1"):
            self.assertNotIn("release/deps", (HERE / name).read_text("utf-8"))

    def test_smoke_database_requires_verify_identity_and_reopens_real_sqlite(self):
        from smoke_db import verify_db, VERIFY_ID
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            appdata = Path(tmp)
            wrong = appdata / "other" / "fox-stars-lab.sqlite3"
            with self.assertRaises(ValueError):
                verify_db(wrong, appdata, "check")
            db = appdata / VERIFY_ID / "fox-stars-lab.sqlite3"
            db.parent.mkdir()
            with self.assertRaises((ValueError, FileNotFoundError)):
                verify_db(db, appdata, "seed")
            with closing(sqlite3.connect(db)) as cx, cx:
                cx.execute("CREATE TABLE repositories(id INTEGER PRIMARY KEY)")
            verify_db(db, appdata, "seed")
            verify_db(db, appdata, "check")
            with closing(sqlite3.connect(db)) as cx, cx:
                cx.execute("DELETE FROM win_01_smoke")
            with self.assertRaises(ValueError):
                verify_db(db, appdata, "check")


    def test_rollback_never_installs_over_the_upgraded_profile(self):
        from smoke_db import NAME, VERIFY_ID, paired_db, verify_db
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            kit = root / "kit"
            kit.mkdir()
            db = root / VERIFY_ID / NAME
            db.parent.mkdir()
            with closing(sqlite3.connect(db)) as cx, cx:
                cx.execute("PRAGMA journal_mode=WAL")
                cx.execute("CREATE TABLE repositories(id INTEGER PRIMARY KEY)")
            verify_db(db, root, "seed")
            paired_db(root, kit, restore=False)
            verify_db(db, root, "mark-upgraded")
            with self.assertRaises(FileExistsError):
                paired_db(root, kit, restore=True)
            verify_db(db, root, "check-upgraded")
            preserved = root / "preserved"
            db.parent.rename(preserved)
            paired_db(root, kit, restore=True)
            verify_db(db, root, "check")
            with self.assertRaises(ValueError):
                verify_db(db, root, "check-upgraded")
            with closing(sqlite3.connect((preserved / NAME).as_uri() + "?mode=ro", uri=True)) as cx:
                self.assertEqual(cx.execute("SELECT count(*) FROM win_01_smoke").fetchone(), (2,))


if __name__ == "__main__":
    unittest.main()
