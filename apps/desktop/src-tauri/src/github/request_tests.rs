use super::*;

const RAW: &str = "https://gist.githubusercontent.com/fixture/0000/raw/snapshot.json";

#[test]
fn authenticated_api_requires_exact_https_origin_before_dispatch() {
    for valid in [
        "https://api.github.com/user/starred",
        "https://api.github.com:443/repositories/1",
    ] {
        assert!(ApiUrl::parse(valid).is_ok());
    }
    for invalid in [
        RAW,
        "https://api.github.com.example.invalid/",
        "http://api.github.com/",
        "https://api.github.com:444/",
        "https://reader@api.github.com/",
        "relative",
    ] {
        assert!(ApiUrl::parse(invalid).is_err());
    }
}

fn metadata(name: &str, file: serde_json::Value) -> String {
    serde_json::json!({
        "id": "0000", "html_url": "about:blank", "files": { (name): file }
    })
    .to_string()
}

#[test]
fn complete_gist_files_preserve_inline_text_without_a_second_request() {
    for name in [ANNOTATION_GIST_FILE, REPOSITORY_LIBRARY_GIST_FILE] {
        for text in ["", "{\"合成\":true}\n"] {
            let body = metadata(name, serde_json::json!({ "content": text, "raw_url": RAW }));
            let actual = read_gist_content(&body, name, "缺文件", "缺原文", |_| {
                panic!("完整内联数据不应发起第二次读取")
            });
            assert_eq!(actual.as_deref(), Ok(text));
        }
    }
}

#[test]
fn absent_or_truncated_gist_text_reads_the_selected_raw_file() {
    for name in [ANNOTATION_GIST_FILE, REPOSITORY_LIBRARY_GIST_FILE] {
        for file in [
            serde_json::json!({ "raw_url": RAW }),
            serde_json::json!({ "truncated": true, "content": "partial", "raw_url": RAW }),
        ] {
            let body = metadata(name, file);
            let actual = read_gist_content(&body, name, "缺文件", "缺原文", |url| {
                assert_eq!(url, RAW);
                Ok("完整合成快照".to_owned())
            });
            assert_eq!(actual.as_deref(), Ok("完整合成快照"));
        }
    }
}

#[test]
fn missing_files_and_unavailable_raw_content_do_not_import_partial_data() {
    let name = ANNOTATION_GIST_FILE;
    for (body, expected) in [
        (
            metadata("other.json", serde_json::json!({ "raw_url": RAW })),
            "缺文件",
        ),
        (
            metadata(
                name,
                serde_json::json!({ "truncated": true, "content": "partial" }),
            ),
            "缺原文",
        ),
        (metadata(name, serde_json::json!({})), "缺原文"),
    ] {
        assert_eq!(
            read_gist_content(&body, name, "缺文件", "缺原文", |_| panic!(
                "不应发起读取"
            )),
            Err(expected.to_owned())
        );
    }
    let body = metadata(
        name,
        serde_json::json!({ "truncated": true, "content": "partial", "raw_url": RAW }),
    );
    let actual = read_gist_content(&body, name, "缺文件", "缺原文", |_| {
        Err("原文不可读".to_owned())
    });
    assert_eq!(actual, Err("原文不可读".to_owned()));
}

#[test]
fn invalid_gist_metadata_does_not_echo_snapshot_fields() {
    let name = ANNOTATION_GIST_FILE;
    let body = metadata(name, serde_json::json!({ "truncated": "fixture-private" }));
    let error = read_gist_content(&body, name, "缺文件", "缺原文", |_| {
        panic!("不应读取原文")
    })
    .unwrap_err();
    assert!(error.contains("响应解析失败"));
    assert!(!error.contains("fixture-private"));
}
