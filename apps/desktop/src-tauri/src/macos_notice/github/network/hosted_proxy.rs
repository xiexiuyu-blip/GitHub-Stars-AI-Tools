//! 只由临时 Windows Runner 上的 system-proxy.ps1 调用；本测试不写注册表。
use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(super) fn check_static_proxy() {
    assert!(cfg!(all(windows, target_arch = "x86_64")));
    for (key, value) in [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("RUNNER_ARCH", "X64"),
    ] {
        assert!(std::env::var(key).as_deref() == Ok(value));
    }
    for key in [
        "ALL_PROXY",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "REQUEST_METHOD",
    ] {
        assert!(
            std::env::var_os(key).is_none(),
            "测试子进程不应继承代理环境变量"
        );
    }
    let port = std::env::var("FSL_WIN01_PROXY_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert!(port > 1024);
    let phase = std::env::var("FSL_WIN01_PROXY_PHASE").unwrap();
    assert!(matches!(phase.as_str(), "on" | "off"));
    tauri::async_runtime::block_on(async {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .unwrap();
        let expected = Url::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        for (raw, kind) in [
            (API, Kind::List),
            (ROOT, Kind::Releases),
            ("https://objects.githubusercontent.com/fixture", Kind::Head),
            (
                "https://release-assets.githubusercontent.com/fixture",
                Kind::Head,
            ),
        ] {
            let q = query(raw, kind).unwrap();
            let selected = system_proxy(&q.url).unwrap();
            if phase == "off" {
                assert!(selected.is_none(), "禁用静态代理后不应命中");
                continue; // 只核对选路，绝不发起直连。
            }
            assert!(
                selected.and_then(|s| Url::parse(&s).ok()).as_ref() == Some(&expected),
                "未选中本次回环代理，拒绝发请求"
            );
            let host = q.url.domain().unwrap().to_owned();
            let request = tokio::spawn(send_with_lookup(q, |_| async {
                panic!("选中 HKCU 代理后绝不能解析目标域名")
            }));
            // 仅接收 CONNECT 后立即答 502；不解析目标、不建立隧道、不转发任何字节。
            tokio::time::timeout(Duration::from_secs(8), async {
                let (mut conn, peer) = listener.accept().await.unwrap();
                assert!(peer.ip().is_loopback());
                let mut header = Vec::new();
                let mut chunk = [0; 512];
                while !header.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = conn.read(&mut chunk).await.unwrap();
                    assert!(n > 0 && header.len() + n <= 4096);
                    header.extend_from_slice(&chunk[..n]);
                }
                let header = std::str::from_utf8(&header).unwrap();
                assert!(
                    header.lines().next() == Some(format!("CONNECT {host}:443 HTTP/1.1").as_str()),
                    "CONNECT authority 与固定目标不符"
                );
                assert!(!header.to_ascii_lowercase().contains("authorization:"));
                conn.write_all(
                    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
                drop(conn);
                assert!(request.await.unwrap().is_err(), "拒绝隧道后不能改为直连");
            })
            .await
            .expect("回环代理未在时限内观察到正确的 CONNECT");
        }
    });
}
