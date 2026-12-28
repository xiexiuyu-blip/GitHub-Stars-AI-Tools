use super::*;
use crate::test_scratch::Scratch;

fn fixture() -> (Scratch, Connection) {
    let path = Scratch::database();
    let db = ensure_ready(&path).unwrap();
    db.execute_batch(
        "BEGIN;
         INSERT INTO github_accounts (id,login,token_ref,updated_at,connection_status) VALUES
         ('1','first','fixture','2026-12-01','disconnected'),('2','second','fixture','2026-12-02','connected');
         INSERT INTO repositories (id,account_id,owner,name,full_name,language,html_url,starred_at) VALUES
         ('1:5','1','first','old','first/old','Rust','https://github.com/first/old','2026'),
         ('2:5','2','second','new','second/new','Rust','https://github.com/second/new','2026');
         INSERT INTO repo_ai_documents(repo_id,summary_zh,one_liner_zh,model,prompt_version,source_hash,generated_at)
         VALUES('2:5','摘要','一句话','fixture','1','h','2026-01-01');
         COMMIT;",
    ).unwrap();
    (path, db)
}

#[test]
fn e231_exports_follow_visible_library_even_offline_and_refuse_ties() {
    let (path, db) = fixture();
    let dest = path.with_extension("out");
    for online in [true, false] {
        if !online {
            db.execute(
                "UPDATE github_accounts SET connection_status='disconnected'",
                [],
            )
            .unwrap();
        }
        for export in [export_csv, export_markdown] {
            let count = export(&path, &dest).unwrap();
            let data = fs::read_to_string(&dest).unwrap();
            println!("export connected={online} rows={count} data={data:?}");
            assert_eq!(count, 1);
            assert!(data.contains("second/new"));
            assert!(!data.contains("first/old"));
        }
    }
    db.execute("UPDATE github_accounts SET updated_at='2026-12-02'", [])
        .unwrap();
    for export in [export_csv, export_markdown] {
        fs::write(&dest, "原文件").unwrap();
        assert!(export(&path, &dest).unwrap_err().contains("账号"));
        assert_eq!(fs::read_to_string(&dest).unwrap(), "原文件");
    }
}

#[test]
fn e231_exports_csv_protect_external_cells_and_preserve_unicode() {
    let (path, db) = fixture();
    db.execute("DELETE FROM repositories WHERE account_id='1'", [])
        .unwrap();
    let dest = path.with_extension("csv");
    db.execute(
        "UPDATE repositories SET full_name='@name/tool',language='+Rust'",
        [],
    )
    .unwrap();
    for prefix in [
        "=",
        "+",
        "-",
        "@",
        " \t=",
        "\r\n",
        "\u{feff}@",
        "＋",
        "＝",
        "－",
        "＠",
        "\u{0001}=",
    ] {
        let cell = format!("{prefix}中文, \"引用\"\r\n下一行");
        db.execute("UPDATE repo_ai_documents SET one_liner_zh=?1", [&cell])
            .unwrap();
        assert_eq!(export_csv(&path, &dest).unwrap(), 1);
        let expected=format!("\u{feff}full_name,language,reading,one_liner\n\"'@name/tool\",\"'+Rust\",\"没看\",\"'{}中文, \"\"引用\"\"\r\n下一行\"\n",prefix.trim_start_matches(' '));
        assert_eq!(fs::read_to_string(&dest).unwrap(), expected);
    }
}
