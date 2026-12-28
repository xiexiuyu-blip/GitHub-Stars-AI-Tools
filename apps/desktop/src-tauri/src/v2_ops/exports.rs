//! 两种导出复用资料库的归属规则。用同一只读快照确定当前账号和条目，断开时仍可导出。
use super::{open_db, reading_label};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn current_library(db: &rusqlite::Connection) -> Result<String, String> {
    crate::local_captures::delivery::visible(db)?
        .map(|(id, _)| id)
        .ok_or_else(|| "无法确定要导出的资料库，请先在设置里连接要导出的 GitHub 账号。".to_owned())
}

/// 导出成 Markdown：当前资料库的全部有效收藏，一行一个，逐行写。返回写了几个。
/// 一句话取中文一句话，没有就退用中文摘要，再没有（还没有 AI 文档行）就退用 GitHub 简介。
pub fn export_markdown(path: &Path, destination: &Path) -> Result<usize, String> {
    let mut db = open_db(path)?;
    let connection = db.transaction().map_err(|_| "无法读取资料库快照")?;
    let account = current_library(&connection)?;
    let mut statement = connection
        .prepare(
            r#"
SELECT repositories.full_name,
       COALESCE(
         NULLIF(trim(repo_ai_documents.one_liner_zh), ''),
         NULLIF(trim(repo_ai_documents.summary_zh), ''),
         NULLIF(trim(repositories.description), ''),
         ''
       )
FROM repositories
LEFT JOIN repo_ai_documents ON repo_ai_documents.repo_id = repositories.id
WHERE repositories.sync_status = 'active' AND repositories.account_id = ?1
ORDER BY repositories.starred_at DESC
"#,
        )
        .map_err(|error| format!("导出准备失败：{error}"))?;
    write_export_file(destination, "导出", |out| {
        writeln!(out, "# Fox Stars Lab 资料库")
            .map_err(|error| export_write_error("导出", &error))?;
        writeln!(out).map_err(|error| export_write_error("导出", &error))?;
        let mut rows = statement
            .query([&account])
            .map_err(|error| format!("导出查询失败：{error}"))?;
        let mut count = 0_usize;
        while let Some(row) = rows
            .next()
            .map_err(|error| format!("导出读取失败：{error}"))?
        {
            let full_name: String = row
                .get(0)
                .map_err(|error| format!("导出读取失败：{error}"))?;
            let one_liner: String = row
                .get(1)
                .map_err(|error| format!("导出读取失败：{error}"))?;
            let flat = one_liner.replace(['\n', '\r'], " ");
            writeln!(out, "- {full_name}：{flat}")
                .map_err(|error| export_write_error("导出", &error))?;
            count += 1;
        }
        Ok(count)
    })
}

/// UTF-8 的字节顺序标记（BOM），3 个字节。Excel（尤其是 Mac 上双击打开）看到它才认出这是 UTF-8，
/// 没有它会把中文当成别的编码读成乱码。只给 CSV 写；Markdown 是给人和 AI 读的文本，不加。
const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// 导出成 CSV：当前资料库的全部有效收藏，逐行写。返回写了几个。一句话取中文一句话，没有就退用中文摘要。
/// 文件开头是 3 个字节的 UTF-8 BOM（`UTF8_BOM`），后面第一行才是表头：用 Excel 打开中文不会乱码。
pub fn export_csv(path: &Path, destination: &Path) -> Result<usize, String> {
    let mut db = open_db(path)?;
    let connection = db.transaction().map_err(|_| "无法读取资料库快照")?;
    let account = current_library(&connection)?;
    let mut statement = connection
        .prepare(
            r#"
SELECT repositories.full_name,
       IFNULL(repositories.language, ''),
       annotations.read_status,
       COALESCE(
         NULLIF(trim(repo_ai_documents.one_liner_zh), ''),
         NULLIF(trim(repo_ai_documents.summary_zh), ''),
         ''
       )
FROM repositories
LEFT JOIN annotations ON annotations.repo_id = repositories.id AND annotations.account_id = repositories.account_id
LEFT JOIN repo_ai_documents ON repo_ai_documents.repo_id = repositories.id
WHERE repositories.sync_status = 'active' AND repositories.account_id = ?1
ORDER BY repositories.starred_at DESC
"#,
        )
        .map_err(|error| format!("CSV 导出准备失败：{error}"))?;
    write_export_file(destination, "CSV 导出", |out| {
        out.write_all(&UTF8_BOM)
            .map_err(|error| export_write_error("CSV 导出", &error))?;
        writeln!(out, "full_name,language,reading,one_liner")
            .map_err(|error| export_write_error("CSV 导出", &error))?;
        let mut rows = statement
            .query([&account])
            .map_err(|error| format!("CSV 导出查询失败：{error}"))?;
        let mut count = 0_usize;
        while let Some(row) = rows
            .next()
            .map_err(|error| format!("CSV 导出读取失败：{error}"))?
        {
            let full_name: String = row
                .get(0)
                .map_err(|error| format!("CSV 导出读取失败：{error}"))?;
            let language: String = row
                .get(1)
                .map_err(|error| format!("CSV 导出读取失败：{error}"))?;
            let reading: Option<String> = row
                .get(2)
                .map_err(|error| format!("CSV 导出读取失败：{error}"))?;
            let one_liner: String = row
                .get(3)
                .map_err(|error| format!("CSV 导出读取失败：{error}"))?;
            writeln!(
                out,
                "{},{},{},{}",
                csv_cell(&full_name),
                csv_cell(&language),
                csv_cell(&reading_label(reading.as_deref())),
                csv_cell(&one_liner)
            )
            .map_err(|error| export_write_error("CSV 导出", &error))?;
            count += 1;
        }
        Ok(count)
    })
}

fn export_write_error(label: &str, error: &std::io::Error) -> String {
    format!("{label}失败：没能写入文件（{error}）。原来的文件没有被改动。")
}

/// 导出文件的写法：先写到同一个文件夹里的临时文件，全部写完才改名成目标文件。
/// 中途出错（读库、写盘都算）就删掉临时文件，原来的目标文件一个字都不动，不会留下半截文件。
/// 目标文件夹不存在就报一句话，不替用户建文件夹。写的时候是边读边写，不把整个资料库读进内存。
pub(super) fn write_export_file(
    destination: &Path,
    label: &str,
    produce: impl FnOnce(&mut dyn Write) -> Result<usize, String>,
) -> Result<usize, String> {
    let parent = match destination.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !parent.is_dir() {
        return Err(format!("{label}失败：目标文件夹不存在，请先建好它再导出。"));
    }
    let Some(file_name) = destination.file_name() else {
        return Err(format!("{label}失败：目标文件名不对。"));
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    let temp_path = parent.join(format!(
        ".{}.{}-{nanos}.exporting",
        file_name.to_string_lossy(),
        std::process::id()
    ));
    let file =
        fs::File::create_new(&temp_path).map_err(|error| export_write_error(label, &error))?;
    let outcome = (|| -> Result<usize, String> {
        let mut writer = std::io::BufWriter::new(file);
        let count = produce(&mut writer)?;
        writer
            .flush()
            .map_err(|error| export_write_error(label, &error))?;
        let file = writer
            .into_inner()
            .map_err(|error| export_write_error(label, error.error()))?;
        file.sync_all()
            .map_err(|error| export_write_error(label, &error))?;
        drop(file);
        fs::rename(&temp_path, destination).map_err(|error| export_write_error(label, &error))?;
        Ok(count)
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    outcome
}

fn csv_cell(value: &str) -> String {
    // CSV 引号只提供字段边界。表格软件还会忽略前导空白并解释公式，故在可疑字段最前面加文本前缀。
    let first = value.trim_start_matches(|c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c,'\u{feff}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{206f}')
    });
    let prefix = if first.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || value[..value.len() - first.len()]
            .chars()
            .any(char::is_control)
    {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}
