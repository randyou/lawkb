//! Client-facing contract tests.
//!
//! These tests intentionally import only `lawkb_app` types. `CLI` and desktop
//! clients must be able to complete their primary flows without naming a
//! `SQLite` workspace, `LanceDB` table, worker process, or provider `DTO`.

use lawkb_app::{
    AnchorStatus, AuthorityStatus, ImportIndexOutcome, IndexDisposition, KbApp, KbError,
    NewDocument, RetrievalMode, RetrievalStrategy, SearchRequest, SourceKind,
};
use tempfile::tempdir;
use time::Date;

fn document(title: &str, text: &str, version: &str) -> NewDocument {
    NewDocument {
        source_kind: SourceKind::Regulation,
        title: title.into(),
        text: text.into(),
        source_id: "contract-test".into(),
        external_version_id: Some(version.into()),
        source_url: Some(format!("https://example.invalid/{version}")),
        format: "text/plain".into(),
        parser_version: "contract-parser-v1".into(),
        authority_status: AuthorityStatus::Effective,
        effective_from: Some(Date::from_calendar_date(2020, time::Month::January, 1).unwrap()),
        effective_to: None,
        jurisdiction: None,
        tags: Vec::new(),
    }
}

fn published(outcome: &ImportIndexOutcome) -> lawkb_app::GenerationId {
    match &outcome.index {
        IndexDisposition::Published { generation_id, .. } => *generation_id,
        IndexDisposition::Pending { reason, .. } => {
            panic!("index unexpectedly remained pending: {reason}")
        }
    }
}

#[tokio::test]
async fn application_contract_covers_import_search_notes_backup_and_resume() {
    let root = tempdir().unwrap();
    let mut app = KbApp::open(root.path()).unwrap();
    let input = document(
        "演示劳动合同规则",
        "第一条 劳动合同解除\n解除劳动合同应当依法支付经济补偿。",
        "employment-v1",
    );

    let imported = app.import_and_index(&input, false).await.unwrap();
    let generation = published(&imported);
    let hit = app
        .search_now("劳动合同解除经济补偿", 5)
        .await
        .unwrap()
        .hits[0]
        .clone();

    let note = app
        .create_note_for_block(hit.block_id, "需要核对通知期限")
        .unwrap();
    let updated = app
        .append_note_revision(note.id, "需要核对通知期限和补偿标准")
        .unwrap();
    assert_eq!(updated.body, "需要核对通知期限和补偿标准");
    assert_ne!(updated.revision_id, note.revision_id);
    assert_ne!(updated.status, AnchorStatus::NeedsReview);
    assert_eq!(app.notes_for_block(hit.block_id).unwrap().len(), 1);
    assert_eq!(app.review_notes().unwrap().len(), 0);

    let maintenance = app.maintenance_snapshot().unwrap();
    assert_eq!(
        maintenance.index.active().map(|info| info.id),
        Some(generation)
    );
    assert_eq!(maintenance.notes_needing_review, 0);

    let backup_parent = tempdir().unwrap();
    let backup = backup_parent.path().join("backup");
    let restored_root = backup_parent.path().join("restored");
    app.create_backup(&backup).unwrap();
    KbApp::restore_backup(&backup, &restored_root).unwrap();

    let mut restored = KbApp::open(&restored_root).unwrap();
    assert!(restored.index_status().unwrap().is_none());
    assert_eq!(restored.notes_for_block(hit.block_id).unwrap().len(), 1);
    let resumed = restored.resume_index().await.unwrap();
    assert!(matches!(resumed, IndexDisposition::Published { .. }));

    let duplicate = restored.import_and_index(&input, false).await.unwrap();
    assert!(duplicate.import.duplicate);
    assert!(matches!(
        duplicate.index,
        IndexDisposition::Published {
            reused_existing: true,
            ..
        }
    ));
}

#[tokio::test]
async fn client_can_request_explicit_lexical_mode_without_backend_details() {
    let root = tempdir().unwrap();
    let mut app = KbApp::open(root.path()).unwrap();
    app.import_and_index(
        &document(
            "演示规则",
            "第一条 个人信息处理\n处理个人信息应当取得同意。",
            "privacy-v1",
        ),
        false,
    )
    .await
    .unwrap();

    let request = SearchRequest::new(
        "个人信息同意",
        5,
        Date::from_calendar_date(2026, time::Month::December, 18).unwrap(),
    )
    .with_retrieval_strategy(RetrievalStrategy::LexicalOnly);
    let result = app.search(&request).await.unwrap();
    assert_eq!(result.mode, RetrievalMode::LexicalOnly);
    assert!(result.hits.iter().all(|hit| hit.dense_rank.is_none()));
    assert!(result.hits.iter().all(|hit| hit.fused_score.is_none()));
}

#[tokio::test]
async fn empty_workspace_reports_retrieval_unavailable_through_facade() {
    let root = tempdir().unwrap();
    let app = KbApp::open(root.path()).unwrap();
    let error = app.search_now("任何问题", 5).await.unwrap_err();
    assert!(matches!(error, KbError::RetrievalUnavailable(_)));
    assert!(app.index_status().unwrap().is_none());
}
