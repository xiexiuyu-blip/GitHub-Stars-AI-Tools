use super::*;
use crate::local_captures::seed_project;

#[test]
fn local_identity_after_full_snapshot_and_second_confirmation() {
    let db = TestDb::new();
    let remote = MockGitHub::default();
    let storage = AppStorage::for_test(db.path.clone());
    seed_project(&db.path, "first", "canonical");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM ai_jobs"), 0);
    let first: String = db.query("SELECT id FROM local_targets");
    let item = local::bind(&db.path, "acct", &first, &remote).unwrap();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    remote.renamed.store(true, SeqCst);
    crate::repository_snapshot::commit_snapshot(
        &storage,
        "acct",
        &[repository(REPO_ID, "fox/renamed")],
    )
    .unwrap();
    let jobs_before = db.query::<i64>("SELECT count(*) FROM ai_jobs");
    let reads_before = remote.name_reads.load(SeqCst) + remote.id_reads.load(SeqCst);
    seed_project(&db.path, "second", "renamed");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM ai_jobs"), jobs_before);
    assert_eq!(
        remote.name_reads.load(SeqCst) + remote.id_reads.load(SeqCst),
        reads_before
    );
    let second: String = db.query("SELECT id FROM local_targets WHERE label='fox/renamed'");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 2);
    db.connection().execute_batch("CREATE TRIGGER interrupt BEFORE UPDATE ON local_origins BEGIN SELECT raise(ABORT,'stop'); END;").unwrap();
    assert!(local::bind(&db.path, "acct", &second, &remote).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 2);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items"), 1);
    db.connection()
        .execute_batch("DROP TRIGGER interrupt")
        .unwrap();
    let item = local::bind(&db.path, "acct", &second, &remote).unwrap();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM repositories WHERE github_repository_id='42' AND full_name='fox/renamed'"),1);
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM repository_renames"),
        1
    );
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM inbox_items WHERE star_github_repository_id='42'"),
        2
    );
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_origins WHERE target_id=(SELECT id FROM local_targets WHERE label='fox/renamed')"),2);
    seed_project(&db.path, "first", "canonical");
    seed_project(&db.path, "second", "renamed");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_captures WHERE (body LIKE '%canonical' AND note='本机对账first') OR (body LIKE '%renamed' AND note='本机对账second')"),2);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_project_urls u JOIN local_captures s ON s.id=u.source_id WHERE instr(s.body,u.url)>0"),2);
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM local_project_urls"),
        2
    );
    assert_eq!(
        local::bind(&db.path, "acct", &second, &remote).unwrap(),
        item
    );
    seed_project(&db.path, "unverified", "canonical");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 2);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_origins WHERE target_id=(SELECT id FROM local_targets WHERE label='fox/renamed')"),2);
    assert!(local::bind(&db.path, "acct", &first, &ReusedName).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets WHERE label='fox/canonical' AND github_repository_id IS NULL"),1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets WHERE label='fox/renamed' AND github_repository_id='42'"),1);
    assert_eq!(
        db.query::<i64>("SELECT coalesce(sum(input_tokens+output_tokens),0) FROM ai_jobs"),
        0
    );
}

struct ReusedName;
impl StarRemote for ReusedName {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        assert_eq!(account, "acct");
        assert!(matches!(
            lookup,
            RepositoryLookup::Name("fox/canonical") | RepositoryLookup::Id(99)
        ));
        Ok(repository("acct:99", "fox/canonical"))
    }
    fn is_starred(&self, _: &str) -> Result<bool, String> {
        panic!("不得查询其他项目")
    }
    fn star(&self, _: &str) -> Result<(), auth::PutError> {
        panic!("不得收藏其他项目")
    }
}
