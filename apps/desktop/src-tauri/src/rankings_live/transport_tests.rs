use super::*;
use crate::{http_fixture::TlsFixture, test_scratch::Scratch};
use reqwest::blocking::{Client, ClientBuilder};

// 只把 localhost 指向夹具；沿用生产客户端配置，测试信任与代理隔离由夹具提供。
fn local_client(server: &TlsFixture, builder: ClientBuilder) -> Client {
    server
        .trust(builder)
        .resolve("localhost", server.addr())
        .build()
        .expect("回环客户端")
}

fn url(server: &TlsFixture, path: &str) -> String {
    format!("https://localhost:{}{path}", server.addr().port())
}

fn target(request: &str) -> &str {
    request.split_ascii_whitespace().nth(1).expect("请求目标")
}

fn assert_requests(server: &TlsFixture, paths: &[&str]) {
    let requests = server.requests();
    let received: Vec<_> = requests.iter().map(|request| target(request)).collect();
    assert_eq!(received, paths);
    for request in requests {
        assert!(request.starts_with("GET "));
        assert!(request
            .lines()
            .any(|line| line.eq_ignore_ascii_case("Accept: application/vnd.github+json")));
        assert!(request
            .lines()
            .any(|line| line.eq_ignore_ascii_case("User-Agent: fox-stars-lab-dev")));
        assert!(!request
            .lines()
            .any(|line| line.to_ascii_lowercase().starts_with("authorization:")));
    }
}

fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

#[test]
fn body_limit_applies_to_both_declared_and_streamed_bytes() {
    const LIMIT: usize = 2_000_000;
    let server = TlsFixture::new(|request| match target(request) {
        "/exact" => reply("200 OK", "", &vec![b'x'; LIMIT]),
        "/declared-over" => b"HTTP/1.1 200 OK\r\nContent-Length: 2000001\r\n\r\n".to_vec(),
        "/chunked-over" => {
            let mut bytes = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
                LIMIT + 1
            )
            .into_bytes();
            bytes.resize(bytes.len() + LIMIT + 1, b'x');
            bytes.extend_from_slice(b"\r\n0\r\n\r\n");
            bytes
        }
        _ => reply("404 Not Found", "", b""),
    });
    let client = local_client(&server, ranking_client_builder());
    assert_eq!(
        http_get(&client, &url(&server, "/exact")).unwrap().len(),
        LIMIT
    );
    for path in ["/declared-over", "/chunked-over"] {
        assert_eq!(
            http_get(&client, &url(&server, path)).unwrap_err(),
            "榜单响应内容过大"
        );
    }
    assert_requests(&server, &["/exact", "/declared-over", "/chunked-over"]);
}

#[test]
fn timeout_is_bounded_and_does_not_retry_or_echo_the_url() {
    assert_eq!(RANKING_TIMEOUT, Duration::from_secs(20));
    let server = TlsFixture::new(|_| {
        std::thread::sleep(Duration::from_millis(1500));
        reply("200 OK", "", b"late")
    });
    let client = local_client(&server, ranking_client_builder());
    let path = "/delayed?synthetic-private-marker";
    assert_eq!(
        http_get_with_timeout(&client, &url(&server, path), Duration::from_millis(750))
            .unwrap_err(),
        "榜单请求超时"
    );
    assert_requests(&server, &[path]);
}

#[test]
fn response_failures_keep_the_previous_snapshot_and_a_later_refresh_recovers() {
    let server = TlsFixture::new(|request| match target(request) {
        "/redirect" => reply("302 Found", "Location: /recover\r\n", b""),
        "/no-location" => reply("302 Found", "", b""),
        "/forbidden" => reply("403 Forbidden", "", b""),
        "/missing" => reply("404 Not Found", "", b""),
        "/server-error" => reply("500 Internal Server Error", "", b""),
        "/limited" => reply(
            "429 Too Many Requests",
            "Retry-After: 0\r\n",
            b"synthetic-private-marker",
        ),
        "/unavailable" => reply("503 Unavailable", "", b"synthetic-private-marker"),
        "/bad-encoding" => reply(
            "200 OK",
            "Content-Type: application/json; charset=windows-1252\r\n",
            b"{\"items\":[{\"full_name\":\"invalid/\xff\"}]}",
        ),
        "/truncated" => b"HTTP/1.1 200 OK\r\nContent-Length: 256\r\n\r\n{\"items\":[]}".to_vec(),
        "/bad-json" => reply("200 OK", "", b"{"),
        "/recover" => reply(
            "200 OK",
            "",
            r#"{"items":[{"full_name":"fixture/new","description":"更新后"}]}"#.as_bytes(),
        ),
        _ => reply("404 Not Found", "", b""),
    });
    let client = local_client(&server, ranking_client_builder());
    let path = Scratch::database();
    let db = v2_ops::ensure_ready(&path).unwrap();
    db.execute_batch("
        INSERT INTO ranking_snapshots(id, source_id, list_key, item_count, fetched_at)
          VALUES ('prior', 'github_search', 'default', 1, '2000-01-01T00:00:00Z');
        INSERT INTO ranking_entries(snapshot_id, rank, full_name) VALUES ('prior', 1, 'fixture/prior');
    ").unwrap();
    let state = || {
        db.query_row(
            "SELECT (SELECT count(*) FROM ranking_snapshots WHERE source_id = 'github_search'),
                (SELECT count(*) FROM ranking_entries WHERE snapshot_id = 'prior'),
                (SELECT full_name FROM ranking_entries WHERE snapshot_id = 'prior' AND rank = 1)",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .unwrap()
    };
    let error = || {
        db.query_row(
            "SELECT last_error FROM ranking_sources WHERE id = 'github_search'",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap()
    };
    let fetch = |endpoint| {
        fetch_into(
            &path,
            "github_search",
            &client,
            &url(&server, endpoint),
            parse_github_search,
        )
    };

    let before = state();
    for (endpoint, cause) in [
        ("/no-location", "302"),
        ("/forbidden", "403"),
        ("/missing", "404"),
        ("/server-error", "500"),
        ("/limited", "429"),
        ("/unavailable", "503"),
        ("/bad-encoding", "UTF-8"),
        ("/truncated", "读取失败"),
        ("/bad-json", "解析失败"),
    ] {
        assert!(fetch(endpoint).contains("保留上次快照"));
        assert_eq!(state(), before);
        let last_error = error();
        assert!(last_error.contains(cause), "{last_error}");
        assert!(!last_error.contains("synthetic-private-marker"));
    }
    assert_eq!(fetch("/redirect"), "github_search 写入 1 条");
    assert_eq!(error(), "");
    assert_eq!(state(), (before.0 + 1, before.1, before.2));
    let saved: String = db
        .query_row(
            "SELECT description FROM ranking_entries WHERE full_name = 'fixture/new'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(saved, "更新后");
    assert_requests(
        &server,
        &[
            "/no-location",
            "/forbidden",
            "/missing",
            "/server-error",
            "/limited",
            "/unavailable",
            "/bad-encoding",
            "/truncated",
            "/bad-json",
            "/redirect",
            "/recover",
        ],
    );
}

#[test]
fn default_sources_keep_their_queries_parsers_and_independent_snapshots() {
    let server = TlsFixture::new(|request| {
        let body = match target(request) {
            "/github_search" => r#"{"items":[{"full_name":"fixture/search"}]}"#,
            "/hn_show" => r#"{"hits":[{"title":"Show HN: 离线样本","objectID":"91"}]}"#,
            "/ossinsight" => r#"{"data":{"rows":[{"repo_name":"fixture/trend"}]}}"#,
            _ => return reply("404 Not Found", "", b""),
        };
        reply("200 OK", "", body.as_bytes())
    });
    let path = Scratch::database();
    let db = v2_ops::ensure_ready(&path).unwrap();
    let client = local_client(&server, ranking_client_builder());
    let notes = refresh_sources(&path, |source, upstream, parse| {
        let expected = match source {
            "github_search" => "https://api.github.com/search/repositories?q=stars:%3E1000+archived:false&sort=stars&order=desc&per_page=15",
            "hn_show" => "https://hn.algolia.com/api/v1/search_by_date?tags=show_hn&hitsPerPage=15",
            "ossinsight" => "https://api.ossinsight.io/v1/trends/repos/?period=past_24_hours",
            _ => panic!("不应访问额外榜单源"),
        };
        // 正式地址仅按字符串核对，绝不交给测试客户端。
        assert_eq!(upstream, expected);
        fetch_into(&path, source, &client, &url(&server, &format!("/{source}")), parse)
    }).unwrap();
    assert_eq!(
        notes,
        "github_search 写入 1 条；hn_show 写入 1 条；ossinsight 写入 1 条"
    );
    for (source, expected) in [
        ("github_search", "fixture/search"),
        ("hn_show", "show-hn/91"),
        ("ossinsight", "fixture/trend"),
    ] {
        let saved: String = db.query_row(
            "SELECT e.full_name FROM ranking_entries e JOIN ranking_snapshots s ON s.id = e.snapshot_id WHERE s.source_id = ?1",
            [source], |row| row.get(0),
        ).unwrap();
        assert_eq!(saved, expected);
    }
    assert!(!v2_ops::source_enabled(&path, "github_trending_html").unwrap());
    assert_requests(&server, &["/github_search", "/hn_show", "/ossinsight"]);
}

#[test]
fn protected_library_is_rejected_by_path_without_opening_it() {
    assert_eq!(
        check_refresh_path(Path::new("fixture/com.foxwork.fox-stars-lab/test.db")).unwrap_err(),
        "拒绝刷新正式库榜单"
    );
    assert!(check_refresh_path(Path::new("fixture/com.foxwork.fox-stars-lab.dev/test.db")).is_ok());
}
