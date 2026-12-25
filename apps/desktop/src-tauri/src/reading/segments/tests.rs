use super::*;
pub(crate) const FILES: [&str; 5] = [
    include_str!("../../../../src/test/reading/01_alerts_nested_lists_and_code_copy.md"),
    include_str!("../../../../src/test/reading/02_duplicate_headings_toc_and_anchors.md"),
    include_str!("../../../../src/test/reading/03_relative_images_parens_and_picture_html.md"),
    include_str!(
        "../../../../src/test/reading/04_adversarial_fake_tokens_unclosed_fence_and_unicode.md"
    ),
    include_str!(
        "../../../../src/test/reading/05_long_32k_segmented_prose_and_code_tail_marker.md"
    ),
];
fn doc(raw: &str) -> Layout {
    parse(&Snapshot {
        repo_id: "7".into(),
        full_name: "org/test".into(),
        source_kind: "readme".into(),
        source_path: "docs/README.md".into(),
        git_ref: "trunk".into(),
        revision: String::new(),
        original_markdown: raw.into(),
        etag: None,
        fetched_at: 0,
    })
}
#[test]
fn five_markdown_files_protect_commands_and_align_utf16() {
    for (idx, raw) in FILES.iter().enumerate() {
        let layout = doc(raw);
        let utf16: Vec<u16> = raw.encode_utf16().collect();
        let mut last = 0;
        let mut sent = String::new();
        for seg in &layout.segments {
            assert!(
                seg.slots
                    .iter()
                    .map(|slot| slot.text.chars().count())
                    .sum::<usize>()
                    <= 3500
            );
            for slot in &seg.slots {
                assert!(slot.start_byte >= last);
                last = slot.end_byte;
                assert_eq!(&raw[slot.start_byte..slot.end_byte], slot.original);
                assert_eq!(
                    String::from_utf16(&utf16[slot.start_utf16..slot.end_utf16]).unwrap(),
                    slot.original
                );
                sent.push_str(&slot.text)
            }
        }
        assert!(!sent.is_empty());
        for bad in [
            "foxflow transcode",
            "FSL_READ01_TAIL_MARKER_SEG_FINAL",
            "npx fox-verify-tail",
            "evil.example",
            "unclosed-fence-test",
            "⟦INL_9999⟧",
            "should_not_fetch",
        ] {
            assert!(!sent.contains(bad), "{bad}")
        }
        if idx == 1 {
            for slug in [
                "installation",
                "installation-1",
                "configuration",
                "configuration-1",
                "configuration-2",
                "api_v2_options",
            ] {
                assert!(
                    layout.headings.iter().any(|h| h.original_slug == slug),
                    "{slug}"
                )
            }
        }
        if idx == 4 {
            assert!(raw.chars().count() > 32_000 && layout.segments.len() > 4);
            assert!(sent.contains("Unique end-of-document verification marker"));
            let changed = doc(&raw.replacen("HyperPipeline is", "HyperPipeline as", 1));
            assert_eq!(changed.segments.len(), layout.segments.len());
            assert_eq!(
                changed
                    .segments
                    .iter()
                    .zip(&layout.segments)
                    .filter(|(a, b)| a.hash != b.hash)
                    .count(),
                1
            );
        }
    }
}
#[test]
fn strict_slots_and_linear_single_line_even_with_unclosed_fence() {
    let slot = Slot::new("Use FOO_HOME for ./test.toml", 0, 0, "test").unwrap();
    assert_eq!(
        slot.restore("用 ⟦INL_0001⟧ 配置 ⟦INL_0002⟧").as_deref(),
        Some("用 FOO_HOME 配置 ./test.toml")
    );
    for bad in [
        "",
        "⟦INL_0002⟧",
        "⟦INL_0001⟧ ⟦INL_0001⟧",
        "⟦INL_0001⟧⟦INL_0002⟧⟦INL_9999⟧",
        "<script>",
        "[link](bad)",
        "rm -rf src",
    ] {
        assert!(slot.restore(bad).is_none())
    }
    assert!(
        doc("curl https://example.invalid\n\n<pre>example</pre>\n\n~~~bash\nignored")
            .segments
            .is_empty()
    );
    let raw = "👩🏽‍💻Café fox ".repeat(9000);
    assert!(doc(&raw).segments.len() > 30);
}
