use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lawkb_worker::{WorkerClient, WorkerClientError};
use tempfile::tempdir;

fn worker_program() -> &'static str {
    env!("CARGO_BIN_EXE_lawkb-worker")
}

#[test]
fn spawned_worker_ping_and_parse_round_trip() {
    let mut client = WorkerClient::spawn(worker_program()).unwrap();
    client.ping(Duration::from_secs(5)).unwrap();
    let parsed = client
        .parse_text(
            "第一条 总则\n正文内容\n\n第二条 分则\n其他内容",
            Some("test-parser"),
            Duration::from_secs(5),
            || false,
        )
        .unwrap();
    assert_eq!(parsed.parser_version, "test-parser");
    assert_eq!(parsed.blocks.len(), 2);
    assert_eq!(parsed.blocks[0].unit_key.as_deref(), Some("第一条"));
}

#[test]
fn cancel_returns_to_caller_and_client_can_recover() {
    let mut client = WorkerClient::spawn(worker_program()).unwrap();
    let large = "正文内容\n".repeat(100_000);
    let polls = AtomicUsize::new(0);
    let result = client.parse_text(&large, None, Duration::from_secs(10), || {
        polls.fetch_add(1, Ordering::Relaxed) >= 2
    });
    assert!(matches!(result, Err(WorkerClientError::Cancelled)));

    let parsed = client
        .parse_text(
            "第一条 恢复\n正常内容",
            None,
            Duration::from_secs(5),
            || false,
        )
        .unwrap();
    assert_eq!(parsed.blocks.len(), 1);
}

#[test]
fn generate_request_is_rejected_without_partial_output_for_missing_model() {
    let mut client = WorkerClient::spawn(worker_program()).unwrap();
    let mut deltas = 0;
    let result = client.generate(
        Path::new("missing-model.gguf"),
        "hello",
        4,
        Duration::from_secs(5),
        || false,
        |_| deltas += 1,
    );
    assert_eq!(deltas, 0);
    assert!(matches!(
        result,
        Err(WorkerClientError::Rejected {
            code: lawkb_worker::ErrorCode::InvalidModel,
            ..
        })
    ));
}

#[test]
fn embed_texts_rejects_missing_pack_with_structured_error() {
    let mut client = WorkerClient::spawn(worker_program()).unwrap();
    let texts = vec!["劳动合同".to_owned()];
    let result = client.embed_texts(
        Path::new("definitely-missing-embedding-pack"),
        &texts,
        Some(1),
        Duration::from_secs(5),
        || false,
    );
    assert!(matches!(
        result,
        Err(WorkerClientError::Rejected {
            code: lawkb_worker::ErrorCode::InvalidModel,
            ..
        })
    ));
}

#[test]
fn spawned_worker_extracts_html_and_recovers_after_corrupt_docx() {
    let directory = tempdir().unwrap();
    let html = directory.path().join("sample.htm");
    std::fs::write(
        &html,
        "<html><body><h2>第一条 告知义务</h2><p>处理敏感数据应当取得单独同意。</p></body></html>",
    )
    .unwrap();
    let corrupt = directory.path().join("corrupt.docx");
    std::fs::write(&corrupt, b"not a zip").unwrap();

    let mut client = WorkerClient::spawn(worker_program()).unwrap();
    let parsed = client
        .parse_file(&html, Duration::from_secs(10), || false)
        .unwrap();
    assert_eq!(
        parsed.document.parser_version,
        lawkb_worker::DOCUMENT_PARSER_VERSION
    );
    assert!(
        parsed
            .document
            .blocks
            .iter()
            .any(|block| block.text.contains("单独同意"))
    );
    assert_eq!(parsed.source_sha256.len(), 64);

    let rejected = client
        .parse_file(&corrupt, Duration::from_secs(10), || false)
        .unwrap_err();
    assert!(matches!(
        rejected,
        WorkerClientError::Rejected {
            code: lawkb_worker::ErrorCode::InvalidRequest,
            ..
        }
    ));
    client.ping(Duration::from_secs(5)).unwrap();
}
