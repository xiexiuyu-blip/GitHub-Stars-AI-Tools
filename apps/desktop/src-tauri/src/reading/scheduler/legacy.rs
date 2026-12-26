//! 旧命令没有逐段确认和重译确认字段。仅允许单段首次主动翻译及完整缓存回看。
use super::*;
use crate::ai::{AiReadmeTranslation, AiRequestConfig};
pub(crate) fn translate(
    path: &Path,
    doc: &Document,
    config: &AiRequestConfig,
    refresh: bool,
) -> Result<AiReadmeTranslation, String> {
    let mut v = view(path, doc)?;
    if refresh || v.segments.len() > 1 && v.estimate.uncached_segments > 0 {
        return Err("请在「看项目说明」中核对用量后开始分段翻译或确认重译。".into());
    }
    if v.estimate.uncached_segments != 0 {
        let seg = v.segments.first().ok_or(EXPIRED)?;
        let request = ReadRequest {
            items: vec![Target {
                document_id: doc.document_id.clone(),
                revision: doc.source.revision.clone(),
                segment_id: seg.segment.id.clone(),
            }],
            request_id: doc.document_id.clone(),
            lang: "zh".into(),
            confirmed: true,
            refresh: false,
            confirm_refresh: false,
        };
        let rows = read(
            path,
            request,
            &super::super::network::Github::current(path)?,
            config,
        )?;
        if let Some(reason) = rows.into_iter().find_map(|r| r.reason) {
            return Err(reason);
        }
        v = view(path, doc)?;
    }
    let raw = &doc.source.original_markdown;
    let mut output = String::new();
    let mut at = 0;
    for part in v.segments {
        let data = part.cached_text_by_slot.ok_or(FORMAT)?;
        for slot in &part.segment.slots {
            output.push_str(raw.get(at..slot.start_byte).ok_or(FORMAT)?);
            // 旧客户端渲染 Markdown，译文按文字实体送出，不能生成链接或 HTML。
            for ch in data.get(&slot.id).ok_or(FORMAT)?.chars() {
                if ch.is_ascii_punctuation() {
                    output.push_str(&format!("&#{};", ch as u32))
                } else {
                    output.push(ch)
                }
            }
            at = slot.end_byte
        }
    }
    output.push_str(raw.get(at..).ok_or(FORMAT)?);
    let n = raw.chars().count();
    Ok(AiReadmeTranslation {
        markdown_zh: output,
        model: "本机分段译文".into(),
        input_tokens: 0,
        output_tokens: 0,
        source_char_count: n,
        translated_char_count: n,
        is_truncated: false,
    })
}
