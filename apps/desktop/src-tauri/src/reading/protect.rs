//! 只处理一个已由解析器划定的文字节点。令牌值只从原文还原。
use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub id: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_utf16: usize,
    pub end_utf16: usize,
    #[serde(skip)]
    pub text: String,
    #[serde(skip)]
    pub original: String,
    #[serde(skip)]
    tokens: Vec<String>,
}

pub(super) fn command(raw: &str) -> bool {
    let word = raw.split_whitespace().next().unwrap_or("");
    matches!(
        word,
        "$" | "sudo"
            | "env"
            | "export"
            | "source"
            | "sh"
            | "bash"
            | "zsh"
            | "cmd"
            | "pwsh"
            | "powershell"
            | "echo"
            | "cd"
            | "ls"
            | "rm"
            | "mkdir"
            | "npx"
            | "pnpm"
            | "yarn"
            | "npm"
            | "pip"
            | "pip3"
            | "uv"
            | "cargo"
            | "go"
            | "node"
            | "python"
            | "python3"
            | "git"
            | "curl"
            | "wget"
            | "brew"
            | "chmod"
            | "make"
            | "ssh"
            | "docker"
            | "docker-compose"
            | "kubectl"
            | "apt"
            | "apt-get"
            | "winget"
            | "choco"
    ) || raw.starts_with("#!")
        || raw.contains(" --")
        || raw.contains(" | ")
        || raw.contains(" && ")
}
fn locked(value: &str, repo: &str) -> bool {
    let v = value.trim_matches(|c| {
        matches!(
            c,
            ',' | '.' | ':' | ';' | '!' | '?' | '(' | ')' | '"' | '\''
        )
    });
    v.eq_ignore_ascii_case(repo)
        || v.contains([
            '/', '\\', '_', '=', '$', '@', '~', '%', '<', '>', '[', ']', '\x60', '{', '}',
        ])
        || v.starts_with("--")
        || v.contains('.')
        || v.starts_with("ghp")
        || v.starts_with("sk-")
        || matches!(
            v,
            "Claude"
                | "Code"
                | "Codex"
                | "Cursor"
                | "Obsidian"
                | "Skill"
                | "Agent"
                | "Docker"
                | "Markdown"
                | "SQLite"
                | "Token"
                | "Webhook"
                | "GitHub"
                | "macOS"
                | "Windows"
        )
        || (v.len() > 1
            && v.bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-'))
}
impl Slot {
    pub fn new(raw: &str, byte: usize, utf16: usize, repo: &str) -> Option<Self> {
        if raw.is_empty()
            || command(raw)
            || raw.contains(['⟦', '⟧'])
            || raw.contains("](")
            || raw.contains("<<<")
            || raw.contains(">>>")
        {
            return None;
        }
        let mut tokens = Vec::new();
        let mut text = String::new();
        let mut prose = false;
        for word in raw.split_inclusive(char::is_whitespace) {
            let key = word.trim_end();
            if locked(key, repo) {
                tokens.push(key.to_owned());
                text.push_str(&format!("⟦INL_{:04}⟧", tokens.len()));
                text.push_str(&word[key.len()..]);
            } else {
                prose |= key.bytes().any(|b| b.is_ascii_alphabetic());
                text.push_str(word)
            }
        }
        if !prose {
            return None;
        }
        Some(Self {
            id: String::new(),
            start_byte: byte,
            end_byte: byte + raw.len(),
            start_utf16: utf16,
            end_utf16: utf16 + raw.encode_utf16().count(),
            text,
            tokens,
            original: raw.to_owned(),
        })
    }
    pub fn restore(&self, translated: &str) -> Option<String> {
        let mut rest = translated.trim();
        if rest.is_empty()
            || rest.len() > self.text.len().saturating_mul(8) + 256
            || rest.chars().any(char::is_control)
            || rest.contains(['<', '>', '\x60', '[', ']', '\\', '/', '$', '|', ';'])
            || rest.contains("&&")
            || command(rest)
        {
            return None;
        }
        let mut result = String::new();
        for (i, value) in self.tokens.iter().enumerate() {
            let (prefix, next) = rest.split_once('⟦')?;
            if prefix.contains('⟧') {
                return None;
            }
            rest = next.strip_prefix(&format!("INL_{:04}⟧", i + 1))?;
            result.push_str(prefix);
            result.push_str(value);
        }
        if rest.contains(['⟦', '⟧']) {
            return None;
        }
        result.push_str(rest);
        Some(result)
    }
}
