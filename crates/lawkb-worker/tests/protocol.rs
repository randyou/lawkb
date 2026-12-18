use std::io::{BufReader, Cursor};

use lawkb_worker::{ClientFrame, ErrorCode, ServerFrame, run};
use serde_json::json;
use tempfile::tempdir;

fn run_lines(input: &str) -> Vec<ServerFrame> {
    let mut reader = BufReader::new(Cursor::new(input.as_bytes().to_vec()));
    let mut output = Vec::new();
    run(&mut reader, &mut output).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn minimal_pdf() -> Vec<u8> {
    let content = b"BT /F1 12 Tf 72 720 Td (PDF legal notice) Tj ET";
    let objects: Vec<(usize, Vec<u8>)> = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
        ),
        (
            4,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        ),
        (
            5,
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream",
                content.len(),
                String::from_utf8_lossy(content)
            )
            .into_bytes(),
        ),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0_usize; objects.len() + 1];
    for (id, body) in objects {
        offsets[id] = pdf.len();
        pdf.extend(format!("{id} 0 obj\n").as_bytes());
        pdf.extend(body);
        pdf.extend(b"\nendobj\n");
    }
    let xref_offset = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for offset in offsets.iter().skip(1) {
        pdf.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    pdf
}

#[test]
fn ping_and_parse_success() {
    let input = [
        json!({"type":"ping","protocol_version":1}).to_string(),
        json!({"type":"parse_text","protocol_version":1,"job_id":"j1","text":"第一条 总则\n正文\n第二条 其他\n正文二"}).to_string(),
    ]
    .join("\n");
    let frames = run_lines(&input);
    assert!(
        frames
            .iter()
            .any(|frame| matches!(frame, ServerFrame::Pong { .. }))
    );
    let success = frames
        .iter()
        .find_map(|frame| match frame {
            ServerFrame::Success { job_id, result, .. } if job_id == "j1" => Some(result),
            _ => None,
        })
        .expect("parse success frame");
    assert_eq!(success.blocks.len(), 2);
    assert_eq!(success.blocks[0].unit_key.as_deref(), Some("第一条"));
}

#[test]
fn malformed_and_unsupported_frames_are_structured_errors() {
    let input = [
        "not-json".to_owned(),
        json!({"type":"parse_text","protocol_version":99,"job_id":"j2","text":"x"}).to_string(),
        json!({"type":"parse_text","protocol_version":1,"job_id":"j3","text":" \n "}).to_string(),
    ]
    .join("\n");
    let frames = run_lines(&input);
    assert!(frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Error {
            code: ErrorCode::InvalidJson,
            ..
        }
    )));
    assert!(frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Error {
            job_id: Some(id),
            code: ErrorCode::UnsupportedVersion,
            ..
        } if id == "j2"
    )));
    assert!(frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Error {
            job_id: Some(id),
            code: ErrorCode::EmptyInput,
            ..
        } if id == "j3"
    )));
}

#[test]
fn cancellation_is_accepted_while_a_large_document_is_parsed() {
    let large = "普通文本".repeat(1_500_000);
    let input = [
        json!({"type":"parse_text","protocol_version":1,"job_id":"cancel-me","text":large})
            .to_string(),
        json!({"type":"cancel","protocol_version":1,"job_id":"cancel-me"}).to_string(),
    ]
    .join("\n");
    let frames = run_lines(&input);
    assert!(frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Cancelled { job_id, .. } if job_id == "cancel-me"
    )));
    assert!(!frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Success { job_id, .. } if job_id == "cancel-me"
    )));
}

#[test]
fn request_json_has_expected_wire_shape() {
    let frame: ClientFrame =
        serde_json::from_value(json!({"type":"cancel","protocol_version":1,"job_id":"x"})).unwrap();
    assert_eq!(
        frame,
        ClientFrame::Cancel {
            protocol_version: 1,
            job_id: "x".into()
        }
    );
}

#[test]
fn parse_file_returns_versioned_result_and_source_hash() {
    let directory = tempdir().unwrap();
    let html = directory.path().join("sample.html");
    std::fs::write(
        &html,
        "<html><body><h2>第一条 告知</h2><p>处理数据应当说明目的。</p></body></html>",
    )
    .unwrap();
    let pdf = directory.path().join("sample.pdf");
    std::fs::write(&pdf, minimal_pdf()).unwrap();

    for (job_id, path, expected) in [
        ("file-1", html, "说明目的"),
        ("file-2", pdf, "PDF legal notice"),
    ] {
        let input = json!({
            "type":"parse_file",
            "protocol_version":1,
            "job_id":job_id,
            "path":path.to_string_lossy()
        })
        .to_string();
        let frames = run_lines(&input);
        let (result, sha256) = frames
            .iter()
            .find_map(|frame| match frame {
                ServerFrame::FileSuccess {
                    job_id: returned_id,
                    result,
                    source_sha256,
                    ..
                } if returned_id == job_id => Some((result, source_sha256)),
                _ => None,
            })
            .expect("file success frame");
        assert_eq!(result.parser_version, lawkb_worker::DOCUMENT_PARSER_VERSION);
        assert!(
            result
                .blocks
                .iter()
                .any(|block| block.text.contains(expected))
        );
        assert_eq!(sha256.len(), 64);
        assert!(sha256.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}

#[test]
fn parse_file_rejects_corrupt_or_unsupported_files() {
    let directory = tempdir().unwrap();
    let corrupt = directory.path().join("corrupt.docx");
    std::fs::write(&corrupt, b"not a zip").unwrap();
    let unsupported = directory.path().join("sample.rtf");
    std::fs::write(&unsupported, b"{\\rtf1}").unwrap();
    for (job_id, path) in [("bad-docx", corrupt), ("bad-ext", unsupported)] {
        let input = json!({
            "type":"parse_file",
            "protocol_version":1,
            "job_id":job_id,
            "path":path.to_string_lossy()
        })
        .to_string();
        let frames = run_lines(&input);
        assert!(frames.iter().any(|frame| matches!(
            frame,
            ServerFrame::Error {
                job_id: Some(id),
                code: ErrorCode::InvalidRequest,
                ..
            } if id == job_id
        )));
    }
}

#[test]
fn generate_frames_are_versioned_and_machine_readable() {
    let request: ClientFrame = serde_json::from_value(json!({
        "type":"generate",
        "protocol_version":1,
        "job_id":"g1",
        "model_path":"model.gguf",
        "prompt":"hello",
        "max_tokens":8
    }))
    .unwrap();
    assert_eq!(
        request,
        ClientFrame::Generate {
            protocol_version: 1,
            job_id: "g1".into(),
            model_path: "model.gguf".into(),
            prompt: "hello".into(),
            max_tokens: 8,
        }
    );
    for frame in [
        ServerFrame::GenerationStarted {
            protocol_version: 1,
            job_id: "g1".into(),
            model_id: "tiny".into(),
        },
        ServerFrame::GenerationDelta {
            protocol_version: 1,
            job_id: "g1".into(),
            text: "hi".into(),
        },
        ServerFrame::GenerationCompleted {
            protocol_version: 1,
            job_id: "g1".into(),
            generated_tokens: 1,
            finish_reason: "stop".into(),
        },
    ] {
        let encoded = serde_json::to_string(&frame).unwrap();
        assert_eq!(
            serde_json::from_str::<ServerFrame>(&encoded).unwrap(),
            frame
        );
    }
}

#[test]
fn generate_rejects_missing_model_with_structured_error() {
    let input = json!({
        "type":"generate",
        "protocol_version":1,
        "job_id":"g-missing",
        "model_path":"definitely-missing.gguf",
        "prompt":"hello",
        "max_tokens":8
    })
    .to_string();
    let frames = run_lines(&input);
    assert!(frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Error {
            job_id: Some(id),
            code: ErrorCode::InvalidModel,
            ..
        } if id == "g-missing"
    )));
}

#[test]
fn embedding_frames_are_versioned_and_machine_readable() {
    let request: ClientFrame = serde_json::from_value(json!({
        "type":"embed_texts",
        "protocol_version":1,
        "job_id":"e1",
        "model_root":"embedding-pack",
        "texts":["劳动合同", "数据保护"],
        "batch_size":2
    }))
    .unwrap();
    assert_eq!(
        request,
        ClientFrame::EmbedTexts {
            protocol_version: 1,
            job_id: "e1".into(),
            model_root: "embedding-pack".into(),
            texts: vec!["劳动合同".into(), "数据保护".into()],
            batch_size: Some(2),
        }
    );
    for frame in [
        ServerFrame::EmbeddingStarted {
            protocol_version: 1,
            job_id: "e1".into(),
            model_id: "bge-small-zh-v1.5".into(),
            dimension: 512,
        },
        ServerFrame::EmbeddingCompleted {
            protocol_version: 1,
            job_id: "e1".into(),
            model_id: "bge-small-zh-v1.5".into(),
            embedding_fingerprint: "fixture@1:512:cls".into(),
            pack_fingerprint: "ab".repeat(32),
            dimension: 512,
            vectors: vec![vec![0.1; 512], vec![0.2; 512]],
        },
    ] {
        let encoded = serde_json::to_string(&frame).unwrap();
        assert_eq!(
            serde_json::from_str::<ServerFrame>(&encoded).unwrap(),
            frame
        );
    }
}

#[test]
fn embed_texts_rejects_missing_pack_with_structured_error() {
    let input = json!({
        "type":"embed_texts",
        "protocol_version":1,
        "job_id":"embed-missing",
        "model_root":"definitely-missing-pack",
        "texts":["hello"],
        "batch_size":1
    })
    .to_string();
    let frames = run_lines(&input);
    assert!(frames.iter().any(|frame| matches!(
        frame,
        ServerFrame::Error {
            job_id: Some(id),
            code: ErrorCode::InvalidModel,
            ..
        } if id == "embed-missing"
    )));
}
