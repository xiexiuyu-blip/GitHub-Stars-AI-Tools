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

// 和浏览器共用原文，分段、翻译与读回走正式路径。
pub(crate) const SMALL:[&str;13]=[
    "# Quick Start\n\nA reliable tool for simple tasks.\n",
    "# Quick Start\n\nDownload &amp; install the app.\n",
    "# Guide\n\n~~Do not use the old method~~. Use the new release instead.\n",
    "# Features\n\n- [x] Import supported files\n- [ ] Export selected files\n",
    "# Overview\n\n|Name|Description|\n|---|---|\n|Cloud|A free optional service|\n",
    "# Important\n\n> [!NOTE]\n> Download the project and open the application.\n",
    "# Main\n\nThe installation instructions are available [here](https://example.org).\n\n```sh\necho tool\n```\n",
    "# Settings\n\nUse the \\*literal\\* markers.\n",
    "# Installation\n\n## Installation-1\n\n## Installation\n\nRead the help page.\n",
    "# Setup\n\nVisit https://example.com/docs to configure the desktop app.\n\nOpen (http://example.org/a(b)), check www.example.net/help! Email dev+read@example.org. Keep ~~obsolete~~ and `run --help`.\n\n~~~sh\ncurl https://example.org/demo\n~~~\n",
    "# Instructions\n\n[^first]: Configure this first.\n\nRead the next step[^first] and continue.\n\nOpen the program now.\n",
    "# Support\n\nVisit https://example.net/wiki/Guide_(intro), then see more details.[^2]\n\n[^2]: Download the release first.\n\n## Desktop\n\nOpen the terminal and type `echo done` to test.\n",
    "# Links\n\n🎯 Visit https://example.net/foo_bar to get started.\n\nCheck https://example.org/data_file?use_proxy=yes&mode=safe_test, then read www.example.org/docs_for_users and email first_last+team@example.org for support.\n",
];
#[test]
fn strike_uses_distinct_text_slots_and_image_paths_are_not_billable() {
    let texts = |source: &str| {
        doc(source)
            .segments
            .into_iter()
            .flat_map(|s| s.slots.into_iter().map(|v| v.original))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        texts(SMALL[2]),
        [
            "Guide",
            "Do not use the old method",
            ". Use the new release instead."
        ]
    );
    let third = texts(FILES[2]);
    assert_eq!(third.len(), 14, "{third:?}");
    assert!(third
        .iter()
        .all(|s| !s.contains("Dark Architecture Flow") && !s.contains("arch diagram")));
}

#[test]
fn bare_links_are_not_translation_slots() {
    let raw = SMALL[9];
    let slots = doc(raw)
        .segments
        .into_iter()
        .flat_map(|s| s.slots)
        .map(|v| v.original)
        .collect::<Vec<_>>();
    assert_eq!(
        slots[..3],
        ["Setup", "Visit", "to configure the desktop app."]
    );
    assert!(slots
        .iter()
        .all(|s| !s.contains("example") && !s.contains("run --help")));
    let text="👩‍💻 Visit HTTPS://example.org/docs?x=2&y=3; write to me@example.net, or use www.example.org.";
    let utf16 = text.encode_utf16().collect::<Vec<_>>();
    for slot in doc(text).segments.into_iter().flat_map(|s| s.slots) {
        assert!(!slot.original.contains("example"), "{}", slot.original);
        assert_eq!(
            String::from_utf16(&utf16[slot.start_utf16..slot.end_utf16]).unwrap(),
            slot.original
        );
    }
    assert!(doc("curl https://example.org/file -o output")
        .segments
        .is_empty());
}

#[test]
fn split_markdown_events_keep_entire_addresses_out_of_prose() {
    for (raw, expected) in [
        (
            SMALL[11],
            vec![
                "Support",
                "Visit",
                "then see more details.",
                "Download the release first.",
                "Desktop",
                "Open the terminal and type",
                "to test.",
            ],
        ),
        (
            SMALL[12],
            vec![
                "Links",
                "🎯 Visit",
                "to get started.",
                "Check",
                "then read",
                "and email",
                "for support.",
            ],
        ),
    ] {
        let layout = doc(raw);
        let slots = &layout.segments[0].slots;
        let utf16 = raw.encode_utf16().collect::<Vec<_>>();
        let actual = slots
            .iter()
            .map(|v| v.original.as_str())
            .collect::<Vec<_>>();
        println!("ADDRESS slots={actual:?}");
        assert_eq!(actual, expected);
        for slot in slots {
            assert_eq!(&raw[slot.start_byte..slot.end_byte], slot.original);
            assert_eq!(
                String::from_utf16(&utf16[slot.start_utf16..slot.end_utf16]).unwrap(),
                slot.original
            );
        }
    }
    assert!(doc("curl https://example.net/foo_bar?q=a_b -o output")
        .segments
        .is_empty());
}
