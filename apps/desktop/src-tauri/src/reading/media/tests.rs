use super::*;
const MD: &str =
    include_str!("../../../../src/test/reading/03_relative_images_parens_and_picture_html.md");
#[test]
fn versioned_candidates_preserve_parentheses_spaces_and_ignore_code() {
    let doc = Snapshot {
        source_kind: "readme".into(),
        repo_id: "42".into(),
        full_name: "demo/tool".into(),
        git_ref: "trunk".into(),
        source_path: "docs/README.md".into(),
        original_markdown: MD.into(),
        revision: String::new(),
        etag: None,
        fetched_at: 0,
    };
    let images = images(&doc);
    let paths = images.iter().map(|i| i.url.path()).collect::<Vec<_>>();
    for path in [
        "/demo/tool/trunk/docs/assets/demo(1).png",
        "/demo/tool/trunk/images/arch%20diagram%20(dark).webp",
        "/demo/tool/trunk/docs/assets/hero-light(2x).png",
        "/demo/tool/trunk/docs/assets/hero-dark(1x).png",
    ] {
        assert!(paths.contains(&path), "{paths:?}");
    }
    assert!(!paths
        .iter()
        .any(|path| path.contains("should_not") || path.contains("inline_html")));
    for bad in [
        "../../elsewhere/x.png",
        "https://raw.githubusercontent.com/demo/tool/HEAD/x.png",
        "https://evil.invalid/x.png",
        "https://raw.githubusercontent.com.evil.invalid/demo/tool/trunk/x.png",
        "a.svg",
        "//localhost/a.png",
        "https://user-images.githubusercontent.com:444/88/a.png",
    ] {
        assert!(resolve(&doc, bad).is_none(), "{bad}");
    }
}

#[test]
fn actual_decode_limited_and_three_permits_shared() {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(5, 7)
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    let result = decode(bytes.get_ref()).unwrap();
    assert!(image::load_from_memory(&result).is_ok());
    for bad in [
        b"<svg><script/></svg>".to_vec(),
        b"<!DOCTYPE html>".to_vec(),
        vec![0; MAX_BYTES as usize + 1],
        result[..16].to_vec(),
    ] {
        assert!(decode(&bad).is_err());
    }
    let permits = vec![acquire().unwrap(), acquire().unwrap(), acquire().unwrap()];
    assert_eq!(*LOADS.0.lock().unwrap(), 3);
    drop(permits);
    assert_eq!(*LOADS.0.lock().unwrap(), 0);
}
