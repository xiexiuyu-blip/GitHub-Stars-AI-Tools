//! 两种聊天协议共用同一份回执。缺项不补零，非法数字不截断。
use crate::spend_guard::MAX_PLAUSIBLE_CALL_TOKENS as MAX;
use serde_json::Value;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Receipt {
    pub input: Option<u64>,
    pub output: Option<u64>,
}

pub(super) fn count(value: &Value, key: &str) -> Option<u64> {
    let v = value.get(key)?;
    let n = if let Some(n) = v.as_u64() {
        n
    } else if let Some(text) = v.as_str() {
        let text = text.trim();
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse::<u64>().ok()?
    } else {
        let f = v.as_f64()?;
        if !f.is_finite() || f.is_sign_negative() || f.fract() != 0.0 || f > MAX as f64 {
            return None;
        }
        f as u64
    };
    (n <= MAX).then_some(n)
}
impl Receipt {
    pub fn new(input: Option<u64>, output: Option<u64>) -> Self {
        let input = input.filter(|n| *n <= MAX);
        let output = output.filter(|n| *n <= MAX);
        if input.unwrap_or_default() + output.unwrap_or_default() > MAX {
            Self::default()
        } else {
            Self { input, output }
        }
    }
    pub fn from_usage(v: &Value, anthropic: bool) -> Self {
        let (i, o) = if anthropic {
            ("input_tokens", "output_tokens")
        } else {
            ("prompt_tokens", "completion_tokens")
        };
        Self::new(count(v, i), count(v, o))
    }
    pub fn full(self) -> Option<(u64, u64)> {
        self.input.zip(self.output)
    }
    /// OpenAI 在末尾发总量。Anthropic 的开始事件只有输入可作凭据，
    /// 初始 output_tokens 只是生成进度，结束事件的累计输出才可用于结算。
    pub fn observe_event(&mut self, data: &str, anthropic: bool) {
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            return;
        };
        if !anthropic {
            if value["usage"].is_object() {
                *self = Self::from_usage(&value["usage"], false);
            }
        } else if value["type"] == "message_start" {
            *self = Self::new(count(&value["message"]["usage"], "input_tokens"), None);
        } else if value["type"] == "message_delta" && value["delta"]["stop_reason"].is_string() {
            *self = Self::new(self.input, count(&value["usage"], "output_tokens"));
        }
    }
    pub fn partial(self) -> bool {
        self.input.is_some() != self.output.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn v231_both_protocols_keep_only_trustworthy_counts() {
        for anthropic in [false, true] {
            let (i, o) = if anthropic {
                ("input_tokens", "output_tokens")
            } else {
                ("prompt_tokens", "completion_tokens")
            };
            let parse = |v: Value| Receipt::from_usage(&v, anthropic);
            assert_eq!(parse(json!({i:0,o:0})).full(), Some((0, 0)));
            assert_eq!(parse(json!({i:0,o:3})).full(), Some((0, 3)));
            assert_eq!(parse(json!({o:3})), Receipt::new(None, Some(3)));
            for bad in [
                json!(-1),
                json!(u64::MAX),
                json!("9999999999999999999999"),
                json!(0.5),
                json!(""),
                json!(null),
                json!(false),
                json!({}),
                json!("-0"),
            ] {
                assert_eq!(parse(json!({i:bad,o:3})), Receipt::new(None, Some(3)));
                assert_eq!(parse(json!({i:4,o:bad})), Receipt::new(Some(4), None));
            }
            assert_eq!(parse(json!({i:MAX,o:MAX})), Receipt::default());
        }
    }
}
