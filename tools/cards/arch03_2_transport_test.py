"""ARCH-03.4B。默认只验静态生产边界；--baseline FULL_SHA 对内存 Git 归档跑相同断言。
--wire 另跑当前工作树的合成回环 Rust 用例，按完整用例名对账；不把静态检查当作实跑。
"""
import argparse
from collections import Counter
from io import BytesIO, StringIO
from unittest.mock import patch
import os
import re
import subprocess
import sys
import unittest
import zipfile

if __package__:
    from . import arch03_contract_test as card, storage_contract_rust as rust
    from .storage_contract_run import mounted_cases
else:
    import arch03_contract_test as card
    import storage_contract_rust as rust
    from storage_contract_run import mounted_cases


# 只把经挂载图证明为 test-only 的文件当夹具，不能按文件名忽略整个子目录。
ENTRIES = [("lib.rs", "."), ("main.rs", ".")]
DEV_ONLY = {"tools/dev-ui/review-harness/review_dump.rs", *(card.APP + "/examples/" + p
            for p in ("perf_baseline.rs", "sync_acl/main.rs", "sync_acl/probe.rs"))}
RUST_PATHS = ["*.rs", "*Cargo.toml"]
NET = set("""reqwest hyper hyper_util ureq curl isahc surf awc reqwest_middleware hf_hub fastembed
    TcpStream TcpListener UdpSocket TlsStream socket2 TcpSocket WebSocket tungstenite tokio_tungstenite
    to_socket_addrs hyper_tls quinn tonic tauri_plugin_http tauri_plugin_updater""".split())
# 仅列一方源码中已知的客户端、套接字、DNS、模型下载入口；不声称依赖内部没有其它联网。
NETWORK_OWNERS = {
    "ai.rs": {"reqwest"}, "auth.rs": {"reqwest"}, "embedding.rs": {"reqwest", "hf_hub", "fastembed"},
    "local_api.rs": {"TcpStream", "TcpListener"},  # 回环服务/停机唤醒，不是外部下载器。
    "github/gist_raw.rs": {"reqwest"},  # 独立的匿名 HTTPS 原文读取器，不允许重定向或附带 GitHub 授权。
    "macos_notice/github/network.rs": {"reqwest", "hyper_util"},
    "macos_notice/transport.rs": {"reqwest"},
    "reading/transport.rs": {"reqwest","hyper_util","to_socket_addrs"},
}
# 非抓取器：系统浏览器打开链接、Finder 打开本地目录。按程序和次数放行，不豁免整个文件。
OPENERS = Counter({("commands/settings.rs", '"' + s + '"'): 1 for s in ("open", "xdg-open")})
OPENERS["commands/system.rs", '"/usr/bin/open"'] = 1
PROCESS = set("""Command CommandExt CommandBuilder Stdio ShellExt tauri_plugin_shell duct subprocess
    async_process xshell cmd_lib popen execve posix_spawn posix_spawnp system CreateProcessA CreateProcessW
    ShellExecuteW ShellExecuteExW WinExec""".split()) - {"system"}  # 普通 Rust 模块也叫 system。
TEMP_IO = set("""HeaderDump header_dump temp_dir tempfile NamedTempFile TempDir OpenOptions File fs
    mkstemp fopen fstream""".split())
PROGRAM = re.compile(r"(?<![\w.-])(?:curl|wget|powershell|pwsh|cmd|sh|bash|zsh|"
                     r"Invoke-(?:WebRequest|RestMethod)|Start-BitsTransfer)(?:\.exe)?(?![\w.-])", re.I)


def projects(root):
    if isinstance(root, zipfile.Path):
        paths = set(root.root.namelist())
    else:
        paths = {os.fsdecode(p) for p in card.git("ls-files", "--cached", "--others", "--exclude-standard",
                                                  "-z", "--", *RUST_PATHS).split(b"\0") if p}
    return {p for p in paths if p.endswith(".rs") or p.split("/")[-1] == "Cargo.toml"}


class ModuleInputs:
    """复用仓库模块图；证书夹具是测试叶节点，只核对存在和挂载，不打开文件。"""
    def __init__(self, src):
        self.src = src

    def __truediv__(self, name):
        return self if str(name) == "http_fixture.rs" else self.src / name

    def is_file(self):
        return (self.src / "http_fixture.rs").is_file()

    def read_text(self, *, encoding):
        return ""


def load(root):
    src = root / card.APP / "src"
    inputs = ModuleInputs(src)
    card.fixture_mount((src / "lib.rs").read_text(encoding="utf-8"), inputs.is_file())
    prod = rust.production_sources(inputs)  # 不按本机 OS 选择分支：仅剔除确定的测试项。
    if leaked := card.TEST_SOURCES.intersection(prod):
        raise ValueError(f"测试文件被挂入生产：{sorted(leaked)}")
    test = rust.load_modules(inputs, ENTRIES, testing=True)
    paths = projects(root)
    other = paths - DEV_ONLY - {card.APP + "/Cargo.toml", card.APP + "/build.rs"}
    for directory, module in (("sync_acl", "lifecycle.rs"), ("sync_acl", "restore_probe.rs"),
                              ("clear_flow", "probe.rs")):
        fixture = card.APP + "/examples/" + directory + "/" + module
        if fixture in other:
            example = root / card.APP / "examples" / directory
            if (module in rust.load_modules(example, [("main.rs", ".")]) or
                    module not in rust.load_modules(example, [("main.rs", ".")], testing=True)):
                raise ValueError("原生窗口验收模块必须只挂载在测试示例中")
            other.remove(fixture)
            if directory == "clear_flow":
                # 只接受被测试示例挂载的探针，未知源码照常拒绝。
                other.remove(card.APP + "/examples/clear_flow/main.rs")
    loose = {p for p, _ in rust.files_under(src) if p.endswith(".rs")} - (prod.keys() | test.keys())
    unknown = loose | {p for p in other if not p.startswith(card.SRC)}
    if unknown:
        raise ValueError(f"有未归类的 Rust 源码或 crate（不可当作夹具略过）：{sorted(unknown)}")
    build = (root / card.APP / "build.rs").read_text(encoding="utf-8")
    return {**prod, "../build.rs": rust.production(build)}, test


def concerns(path, ts):
    """在 token 上查进程构造、程序字面量、落盘和其它网络栈；注释不参与，字符串不冒充代码。"""
    domain = card.domain_path(path)
    allowed_net = ({"reqwest", "to_socket_addrs"} if domain == "inbox_fetch" else {"reqwest"}
                   if domain else NETWORK_OWNERS.get(path, set()))
    issues = Counter()
    openers = Counter()
    # Windows 文件夹和 HTTP(S) URL 共用系统的 open 动作；没有命令行参数，也不能任选 verb。
    signature = list(rust.tokens("fn ShellExecuteW(window: *mut c_void, verb: *const u16, file: *const u16, parameters: *const u16, directory: *const u16, show: i32,) -> *mut c_void;"))
    call = list(rust.tokens("ShellExecuteW(ptr::null_mut(), windows_open_verb().as_ptr(), wide.as_ptr(), ptr::null(), ptr::null(), 1)"))
    native_open = Counter()
    for i, t in enumerate(ts):
        if t == "Command" and ts[i+1:i+4] == ["::", "new", "("]:
            program = ts[i+4] if ts[i+5:i+6] == [")"] else "<动态程序>"
            openers[path, program] += 1
        elif t == "ShellExecuteW" and path == "commands/windows_open.rs":
            if ts[i-1:i-1+len(signature)] == signature:
                native_open["declaration"] += 1
            elif ts[i:i+len(call)] == call or ts[i:i+len(call)+1] == call[:-1] + [",", ")"]:
                native_open["call"] += 1
            else:
                issues["未核对的 Windows 系统打开动作"] += 1
        elif t in PROCESS or (ts[i:i+2] == ["system", "("] and ts[i-1:i] == ["::"]):
            issues["进程 API " + t] += 1
        if t in NET - allowed_net:
            issues["未登记联网来源 " + t] += 1
        if ts[i:i+2] == ["include", "!"] or (t == "cfg_attr" and ts[i+1:i+2] == ["("]
                                              and "path" in ts[i+2:rust.end(ts, i+1)]):
            issues["不能静态归类的源文件装配 " + t] += 1
        if domain:
            if t in TEMP_IO or t.lower().startswith(("curl", "wget", "winhttp")):
                issues["进程外传输或文件 I/O " + t] += 1
            value = rust.literal(t)
            if value is not None and (m := PROGRAM.search(value)):
                issues["程序字面量 " + m[0]] += 1
    if path == "commands/windows_open.rs" and native_open != Counter(declaration=1, call=1):
        issues["Windows 打开动作必须只有一处声明和一次固定调用"] += 1
    for (_, program), count in (openers - OPENERS).items():
        issues["子进程 Command::new(" + program + ")"] += count
    return [f"{path}: {label} ×{n}" for label, n in sorted(issues.items())]


# 回环夹具可替换 builder / 已审 IP 的套接字，不能替换下面的生产适配层。
# 锚点必须在指定的真实函数或 impl 内；四个入口与请求/读取接缝都核对。
WIRING = {
    "inbox_fetch": {
        "PageFetcher for SafePageFetcher::get": ["fetch_guarded(url, &StdResolver", "PageRequest::Get.pinned(next, ip)"],
        "PageFetcher for SafePageFetcher::resolve_short_url": ["resolve_short_url_guarded(url, &StdResolver",
                                                              "PageRequest::Head.pinned(next, ip)"],
        "fetch_guarded": ["gate_request(&current)?", "resolve_hop(&parsed,resolver)?", "transport(&current,ip)?"],
        "resolve_short_url_guarded": ["gate_request(&current)", "resolve_hop(&parsed,resolver)", "transport(&current,ip)"],
        "resolve_hop": [".resolve(host,443)", "checked_ip(&ips)"],
        "checked_ip": [".any(ip_is_blocked)"],
        "pinned_target": ["gate_request(url)?", "ip_is_blocked(ip)", "SocketAddr::new(ip,443)"],
        "PageRequest::pinned": ["pinned_target(url,ip)?", "self.send(reqwest::blocking::Client::builder(), &url, addr, self.timeout()"],
        "PageRequest::timeout": ["Self::Get => Duration::from_secs(10)", "Self::Head => Duration::from_secs(6)"],
        "PageRequest::send": [".https_only(true)", ".no_proxy()", ".redirect(reqwest::redirect::Policy::none())",
                             ".dns_resolver(std::sync::Arc::new(NoFallbackDns))", ".resolve(host,addr)",
                             ".connect_timeout(Duration::from_secs(6))", "read_page_response(",
                             "self.start_request(&client,url,timeout)"],
        "PageRequest::start_request": [".get(url.clone())", ".head(url.clone())", "request.timeout(timeout).send()"],
        "read_page_response": [".take(MAX_BODY_BYTES as u64 + 1)", "decode_page(&bytes,&headers)?"],
        "read_limited": ["reader.take((MAX_DECODED_BYTES as u64).saturating_add(1))"],
    },
    "rankings_live": {
        "refresh_default_sources": ["ranking_client_builder().build()", "fetch_into(path,source_id,&client,url,parse)"],
        # 基线 reqwest 默认跟随跳转；是否跟随及最终非 2xx 是否保留快照由具名回环用例证明。
        "ranking_client_builder": ["reqwest::blocking::Client::builder()"],
        "fetch_into": ["http_get(client,url)"],
        "http_get": ["http_get_with_timeout(client,url,RANKING_TIMEOUT)"],
        "http_get_with_timeout": ["client.get(url)", ".timeout(timeout).send()", "!status.is_success()",
                                  ".take(MAX_RANKING_BODY_BYTES+1)"],
    },
    "web_fetch": {
        "HttpFetcher for ReqwestFetcher::get": ["Self::get_with_builder(reqwest::blocking::Client::builder(),url,headers)"],
        "ReqwestFetcher::get_with_builder": ["validate_request(url,headers)?", "timed_get(&build_client(builder)?,url,REQUEST_TIMEOUT)",
                                             "request.header(*name,*value)", "request.send()", "read_body(response)?"],
        "build_client": [".https_only(true)", ".redirect(redirect_policy())", ".referer(false)"],
        "timed_get": ["client.get(url).timeout(timeout)"],
        "validate_request": ['eq_ignore_ascii_case("proxy-authorization")', 'eq_ignore_ascii_case("authorization")',
                             'url.host_str() != Some("api.github.com")', "url.port_or_known_default() != Some(443)"],
        "read_body": [".take(MAX_BODY_BYTES+1)", "body.len() as u64 > MAX_BODY_BYTES"],
    },
}
LIMITS = {
    "inbox_fetch": ["MAX_BODY_BYTES:usize=6_000_000;", "MAX_DECODED_BYTES:usize=16_000_000;", "MAX_REDIRECTS:usize=3;"],
    "rankings_live": ["RANKING_TIMEOUT:Duration=Duration::from_secs(20);", "MAX_RANKING_BODY_BYTES:u64=2_000_000;"],
    "web_fetch": ["REQUEST_TIMEOUT:StdDuration=StdDuration::from_secs(20);", "MAX_BODY_BYTES:u64=2_000_000;"],
}


def has(ts, code):
    seq = list(rust.tokens(code))
    return any(t == seq[0] and ts[i:i+len(seq)] == seq for i, t in enumerate(ts))


def functions(ts):
    for _, attrs, _, h, body in rust.module_items(ts):
        if body is None:
            continue
        if h[:1] == ["fn"]:
            yield h[1], attrs, body
        if h[:1] == ["impl"]:
            for a, _, method, b in rust.items(body):
                if method[:1] == ["fn"] and b is not None:
                    yield " ".join(h[1:]) + "::" + method[1], attrs + a, b


class ProductionBoundary(unittest.TestCase):
    root = card.ROOT

    @classmethod
    def setUpClass(cls):
        cls.prod, cls.testing = load(cls.root)

    def test_no_process_temp_headers_or_unreviewed_network_source(self):
        problems = [p for path, ts in self.prod.items() for p in concerns(path, ts)]
        self.assertFalse(problems, "\n" + "\n".join(problems))

    def test_public_reading_transport_has_dedicated_auth_and_per_hop_checks(self):
        ts = self.prod["reading/transport.rs"]
        checks = {
            "builder": [".https_only(true)", ".redirect(reqwest::redirect::Policy::none())",
                        ".retry(reqwest::retry::never())", ".timeout(Duration::from_secs(15))"],
            "route": ["check(url,api)?", "builder().no_proxy().resolve_to_addrs(host,&peers)"],
            "send": ["check(&url,api)? != r.host || !api && token.is_some()", ".remote_addr()",
                     "r.peers.contains(&peer)"],
            "api": ["send(&route(&url,true)?,url,true,token,etag)?", "read(res,MAX_JSON)?"],
            "image_with": ["check(&url,false)?", "send(&connect(&url)?,url.clone(),false,None,None)?",
                           "next.path()!=url.path()||next.host()!=url.host()"],
        }
        production = {name: body for name, _, body in functions(ts)}
        for key, snippets in checks.items():
            for code in snippets:
                self.assertTrue(has(production[key],code), key+" 缺少 "+code)

    def test_four_production_adapters_and_limits(self):
        for domain, calls in WIRING.items():
            with self.subTest(domain=domain):
                facade = domain + ".rs"
                self.assertIn(facade, self.prod)
                self.assertIn(([], "", ["mod", domain], None), rust.items(self.prod["lib.rs"]))
                ts = self.prod[facade]
                for limit in LIMITS[domain]:
                    self.assertTrue(has(ts, "const " + limit), limit)
                bodies = list(functions(ts))
                for name, required in calls.items():
                    matches = [(a, b) for n, a, b in bodies if n == name]
                    self.assertEqual(len(matches), 1, name + " 缺少唯一生产实现")
                    attrs, body = matches[0]
                    self.assertFalse(any(a[:1] in (["cfg"], ["cfg_attr"]) for a in attrs), name)
                    for snippet in required:
                        self.assertTrue(has(body, snippet), f"{name} 缺少生产接线 {snippet}")


# 任一项被删除或改成 ignored 都不能由“退出 0、过滤命中 0”代替。新同域用例也须逐名通过。
CORE_CASES = {
    "inbox_fetch": ["pinned_get_uses_original_tls_name_and_host_not_proxy_or_credentials",
                    "pinned_socket_receives_original_dns_sni_in_client_hello",
                    "get_re_resolves_and_pins_each_of_three_redirects_to_its_own_socket",
                    "get_stops_before_mixed_rebinding_or_fourth_redirect",
                    "short_chain_stays_head_ignores_body_and_only_resolves_final_destination",
                    "wire_size_limits_skip_declared_streamed_and_inflated_overflow",
                    "read_timeout_after_headers_and_partial_body_is_still_a_timeout"],
    "rankings_live": ["body_limit_applies_to_both_declared_and_streamed_bytes",
                      "timeout_is_bounded_and_does_not_retry_or_echo_the_url",
                      "response_failures_keep_the_previous_snapshot_and_a_later_refresh_recovers"],
    "web_fetch": ["https_redirect_drops_auth_across_hosts", "https_redirect_drops_auth_across_ports",
                  "https_rejects_proxy_auth_wrong_origin_and_embedded_credentials",
                  "https_follows_five_redirects_but_never_sends_the_sixth",
                  "https_body_limit_utf8_and_short_read_keep_distinct_redacted_errors"],
}


def wire_cases(prod, testing):
    files = {p: ts for p, ts in testing.items() if any(
        p in (d + "/transport_tests.rs", d + "/transport_tests/mod.rs") or
        p.startswith(d + "/transport_tests/") for d in card.DOMAINS)}
    if files.keys() & prod.keys():
        raise ValueError("回环夹具被挂入生产")
    cases = mounted_cases(files)
    required = {f"{d}::transport_tests::{n}" for d, names in CORE_CASES.items() for n in names}
    missing = required - cases
    if missing:
        raise ValueError(f"没有挂载必要的回环用例：{sorted(missing)}")
    return cases | {"web_fetch::tests::total_timeout_covers_redirect_and_slow_streaming_body"}


def check_run(expected, passed, code):
    if code or not expected or Counter(passed) != Counter(expected):
        raise ValueError(f"Rust 回环未通过：退出 {code}，实过 {len(passed)}/{len(expected)}；"
                         f"缺项 {sorted(expected - set(passed))}，重复/多出 {sorted(Counter(passed) - Counter(expected))}")


def run_filter(group, expected):
    if not group or not expected:
        raise ValueError("拒绝空过滤词或零个预期回环用例")
    cmd = [card.ROOT / "tools/cards/run.sh", "rust-test", group]
    env = dict(os.environ, CARGO_NET_OFFLINE="true", HF_HUB_OFFLINE="1", ORT_SKIP_DOWNLOAD="1")
    with subprocess.Popen(cmd, cwd=card.ROOT, env=env, stdout=subprocess.PIPE, text=True) as child:
        passed = []
        for line in child.stdout:
            print(line, end="", flush=True)
            if m := re.fullmatch(r"test (\S+) \.\.\. ok", line.strip()):
                passed.append(m[1])
        check_run(expected, passed, child.wait())


def run_wire():
    prod, tests = load(card.ROOT)
    if "http_fixture.rs" not in tests:
        raise ValueError("缺少已挂载的测试专用 TLS 夹具")
    expected = wire_cases(prod, tests)
    print(f"实跑 {len(expected)} 个具名 Rust 用例（合成数据/回环）", flush=True)
    # run.sh rust-test 接收一个过滤词；逐组核对完整测试名、次数与退出码。
    groups = [d + "::transport_tests::" for d in card.DOMAINS]
    groups.append("web_fetch::tests::total_timeout_covers_redirect_and_slow_streaming_body")
    for group in groups:
        run_filter(group, {name for name in expected if name.startswith(group)})


class Counterexamples(unittest.TestCase):
    def test_certificate_fixture_is_opaque_only_in_the_test_graph(self):
        for mount, allowed in [("#[cfg(test)] mod http_fixture;", True),
                               ("#[cfg(windows)] mod http_fixture;", False), ("", False)]:
            with self.subTest(mount=mount), zipfile.ZipFile(BytesIO(), "w") as z:
                for path, data in [(card.SRC + "lib.rs", mount), (card.SRC + "main.rs", "fn main() {}"),
                                   (card.APP + "/build.rs", "fn main() {}"),
                                   (card.SRC + "http_fixture.rs", b"\xff")]:
                    z.writestr(path, data)  # 不可解码：读了夹具正文就会失败，无需真的生成证书。
                if allowed:
                    prod, tests = load(zipfile.Path(z))
                    self.assertNotIn("http_fixture.rs", prod)
                    self.assertIn("http_fixture.rs", tests)
                else:
                    with self.assertRaisesRegex(ValueError, "http_fixture"):
                        load(zipfile.Path(z))

    def test_wire_uses_the_repo_runner_offline(self):
        group = "web_fetch::transport_tests::"
        case = group + "synthetic"
        with patch.object(subprocess, "Popen") as spawn, patch("sys.stdout", new_callable=StringIO):
            child = spawn.return_value.__enter__.return_value
            child.stdout = [f"test {case} ... ok\n"]
            child.wait.return_value = 0
            run_filter(group, {case})
            args, options = spawn.call_args
            self.assertEqual(list(map(str, args[0])), [str(card.ROOT / "tools/cards/run.sh"), "rust-test", group])
            self.assertEqual(options["env"]["CARGO_NET_OFFLINE"], "true")
            child.stdout = ["running 0 tests\n"]
            with self.assertRaises(ValueError):
                run_filter(group, {case})

    def test_windows_child_after_test_block_is_production(self):
        with zipfile.ZipFile(BytesIO(), "w") as z:
            z.writestr("lib.rs", "mod web_fetch;")
            z.writestr("web_fetch.rs", '#[cfg(test)] mod history { fn old(){ Command::new("curl"); } }'
                       '#[cfg(windows)] mod windows; #[cfg(test)] mod transport_tests;')
            z.writestr("web_fetch/windows.rs", 'use std::process::Command as Run; '
                       'fn send(){ Run::new(r"C:\\bin\\wget.exe"); std::env::temp_dir(); }')
            z.writestr("web_fetch/transport_tests.rs", 'fn old(){ Command::new("curl"); }')
            tree = rust.load_modules(zipfile.Path(z), [("lib.rs", ".")])
        self.assertEqual(set(tree), {"lib.rs", "web_fetch.rs", "web_fetch/windows.rs"})
        self.assertFalse(concerns("web_fetch.rs", tree["web_fetch.rs"]))
        report = " ".join(concerns("web_fetch/windows.rs", tree["web_fetch/windows.rs"]))
        for problem in ("Command", "wget.exe", "temp_dir"):
            self.assertIn(problem, report)

    def test_decoys_wrappers_and_new_network_owner(self):
        ts = rust.production('/* reqwest::blocking::Client::builder() */ fn f(){let _="client.send()";}')
        self.assertFalse(has(ts, "client.send()"))
        for code in ('Command::new("sh")', 'duct::cmd(program, args)', 'OpenOptions::new()',
                     'fs::write(path, bytes)', 'let s="powershell -command Invoke-WebRequest";'):
            self.assertTrue(concerns("inbox_fetch/nested/worker.rs", rust.production(code)), code)
        self.assertTrue(concerns("future.rs", rust.production("use reqwest as http;")))
        self.assertTrue(concerns("commands/settings.rs", rust.production('Command::new("other")')))

    def test_windows_open_is_not_a_general_process_exception(self):
        for path, code in [
            ("commands/windows_open.rs", "ShellExecuteW(hwnd, verb, file, args, dir, show)"),
            ("commands/settings.rs", 'Command::new("rundll32")'),
            ("web_fetch/windows.rs", "ShellExecuteW(ptr::null_mut(), windows_open_verb().as_ptr(), wide.as_ptr(), ptr::null(), ptr::null(), 1)"),
        ]:
            with self.subTest(path=path):
                self.assertTrue(concerns(path, rust.production(code)))

    def test_runtime_needs_every_named_pass_once(self):
        for passed, code in (([], 0), (["wire", "wire"], 0), (["wire"], 1)):
            with self.assertRaises(ValueError):
                check_run({"wire"}, passed, code)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--baseline", metavar="FULL_SHA", help="只验证本地提交归档，不启动 Cargo")
    mode.add_argument("--wire", action="store_true", help="只针对当前工作树，通过 run.sh 实跑；不可与 --baseline 合用")
    args = parser.parse_args()
    try:
        if args.baseline is not None:
            with card.archive(args.baseline, RUST_PATHS) as root:
                class Snapshot(ProductionBoundary):
                    pass
                Snapshot.root = root
                suite = unittest.defaultTestLoader.loadTestsFromTestCase(Snapshot)
                print(f"静态生产门禁：归档 {args.baseline}（不运行历史代码）", flush=True)
                return int(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
        print("静态生产门禁：工作树（不代表联网行为通过）", flush=True)
        result = unittest.main(argv=[sys.argv[0]], exit=False, verbosity=2).result
        if not result.wasSuccessful():
            return 1
        if args.wire:
            run_wire()
    except (card.BaselineUnavailable, OSError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        print(f"验证阻塞：{error}", file=sys.stderr)
        return 2
    except ValueError as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
