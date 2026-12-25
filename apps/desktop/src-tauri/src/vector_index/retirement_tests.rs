use super::*;
use crate::{
    db::migrations,
    storage::{DatabaseGeneration, LibrarySwitch},
    test_scratch::Scratch,
};

#[test]
fn r3_vector_writer_drains_before_handoff_and_late_publish_cannot_replace_new_bucket() {
    let path = Scratch::database();
    migrations::migrate_database(&path).unwrap();
    let generation = DatabaseGeneration::capture(&path).unwrap();
    let root = path.parent().unwrap().join("vector-index");
    let index = ZvecRepositoryIndex {
        base_dir: root.clone(),
        generation: Some(generation.clone()),
    };
    let active = generation.enter().unwrap();
    assert!(LibrarySwitch::begin(&path, false).is_err());
    drop(active);
    let mut gate = LibrarySwitch::begin(&path, false).unwrap();
    gate.installing().unwrap();
    gate.restored();
    drop(gate);
    let fresh = ZvecRepositoryIndex {
        base_dir: root,
        generation: Some(DatabaseGeneration::capture(&path).unwrap()),
    };
    let records = vec![RepositoryVectorRecord {
        account_id: "fixture".into(),
        repo_id: "kept".into(),
        model: "test".into(),
        source_hash: "fresh".into(),
        vector: vec![1., 0., 0.],
    }];
    fresh
        .replace_bucket("fixture", "test", 3, &records)
        .unwrap();
    let fingerprint = fresh.bucket_fingerprint("fixture", "test", 3).unwrap();
    assert!(index.replace_bucket("fixture", "test", 3, &[]).is_err());
    assert_eq!(fresh.count("fixture", "test", 3).unwrap(), 1);
    assert_eq!(
        fresh.bucket_fingerprint("fixture", "test", 3).unwrap(),
        fingerprint
    );
}
