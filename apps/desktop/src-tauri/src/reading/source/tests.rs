use super::*;
use crate::web_fetch::HttpResponse;
use serde_json::json;
pub(crate) struct Fake {
    pub name: String,
    pub private: bool,
    pub text: String,
}
impl PublicApi for Fake {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        let body = if path.ends_with("/readme?ref=trunk") {
            if etag == Some("one") {
                return Ok(HttpResponse {
                    status: 304,
                    headers: vec![],
                    body: String::new(),
                });
            }
            json!({"encoding":"base64","sha":"a".repeat(40),"path":"docs/README.md","content":STANDARD.encode(&self.text)})
        } else {
            assert!(path.starts_with("/repos/"));
            json!({"id":7,"private":self.private,"visibility":"public","full_name":self.name,"default_branch":"trunk","description":"Public only"})
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("etag".into(), "one".into())],
            body: body.to_string(),
        })
    }
}

#[test]
fn public_source_requires_both_proofs_id_name_and_versioned_path() {
    let mut api = Fake {
        name: "Org/Repo".into(),
        private: false,
        text: "完整内容".into(),
    };
    let mut reference = SourceRef {
        full_name: "org/repo".into(),
        repo_id: None,
        description_only: false,
        cached_only: false,
        active_only: false,
    };
    let source = verify(&api, &reference, None).unwrap();
    assert!(source.valid());
    assert_eq!(source.source_path, "docs/README.md");
    assert_eq!(source.git_ref, "trunk");
    assert_eq!(
        verify(&api, &reference, Some(&source))
            .unwrap()
            .original_markdown,
        api.text
    );
    api.private = true;
    assert!(verify(&api, &reference, Some(&source)).is_err());
    api.private = false;
    reference.repo_id = Some("9".into());
    assert!(verify(&api, &reference, None).is_err());
    reference.repo_id = None;
    api.name = "org/renamed".into();
    assert!(verify(&api, &reference, None).is_err());
    for raw in [
        "",
        "org/..",
        "repo/x?q=1",
        "org/name/path",
        "private",
        "https://github.com/a/b",
    ] {
        assert!(!valid_name(raw));
    }
    assert!(public_repo(&json!({"id":7,"private":false,"full_name":"a/b"})).is_none());
    assert!(public_repo(&json!({"id":7,"visibility":"public","full_name":"a/b"})).is_none());
}
