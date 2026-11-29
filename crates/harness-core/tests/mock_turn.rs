//! Offline chat→tool→answer turn against a local mock OpenAI-compatible
//! server: proves the loop executes a built-in tool and feeds the result back,
//! with no network, key or UI.

use std::sync::Arc;

use harness_core::agent::{self, LoopEvent, LoopInput};
use harness_core::api::{ChatOptions, Message};
use harness_core::tools::ToolRegistry;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

fn sse(chunks: &[&str]) -> String {
    let mut out = String::new();
    for c in chunks {
        out.push_str(&format!("data: {c}\n\n"));
    }
    out.push_str("data: [DONE]\n\n");
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
        out.len()
    )
}

/// Serve one canned response per connection, in order; returns the base URL.
async fn mock_server(responses: Vec<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for resp in responses {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let _ = sock.read(&mut buf).await;
            sock.write_all(resp.as_bytes()).await.unwrap();
            let _ = sock.shutdown().await;
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn a_turn_calls_a_tool_and_answers_from_its_output() {
    let dir = std::env::temp_dir().join(format!("aura-mock-turn-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("note.txt"), "mock-secret-42").unwrap();

    let call = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"note.txt\"}"}}]},"finish_reason":null}]}"#;
    let call_done = r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#;
    let text = r#"{"choices":[{"delta":{"content":"It says mock-secret-42."},"finish_reason":null}]}"#;
    let text_done = r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#;
    let base = mock_server(vec![sse(&[call, call_done]), sse(&[text, text_done])]).await;

    let mut registry = ToolRegistry::new(true);
    registry.set_cwd(&dir);
    let (_appr_tx, appr_rx) = agent::approval_channel();
    let input = LoopInput {
        http: reqwest::Client::new(),
        api_key: "test".into(),
        history: vec![Message::user("what does note.txt say?")],
        opts: ChatOptions { base_url: Some(base), ..Default::default() },
        registry,
        mcp: Arc::new(Mutex::new(Default::default())),
        approvals: appr_rx,
        subagent: None,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    tokio::spawn(async move {
        let _ = agent::run(input, tx).await;
    });

    let (mut tool_out, mut answer, mut approvals) = (String::new(), String::new(), 0);
    while let Some(ev) = rx.recv().await {
        match ev {
            LoopEvent::ToolRequested { needs_approval, .. } => approvals += needs_approval as u32,
            LoopEvent::ToolFinished { output, .. } => tool_out = output,
            LoopEvent::Content(c) => answer.push_str(&c),
            LoopEvent::Finished { rounds } => {
                assert_eq!(rounds, 2);
                break;
            }
            LoopEvent::Failed(e) => panic!("loop failed: {e}"),
            _ => {}
        }
    }
    assert_eq!(approvals, 0);
    assert!(tool_out.contains("mock-secret-42"), "{tool_out}");
    assert_eq!(answer, "It says mock-secret-42.");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn agent_loop_auto_switches_4_account_pool_on_daily_429() {
    let dir = std::env::temp_dir().join(format!("aura-pool-failover-{}", uuid::Uuid::new_v4()));
    let aura_dir = dir.join("aura");
    let harness_dir = dir.join("harness");
    std::fs::create_dir_all(&aura_dir).unwrap();
    std::env::set_var("AURA_HOME", &aura_dir);
    std::env::set_var("AURA_HARNESS_HOME", &harness_dir);

    let slots = vec![
        harness_core::keypool::KeySlot {
            label: "milodule3@gmail.com".into(),
            key: "kilo-acc-1".into(),
            enabled: true,
        },
        harness_core::keypool::KeySlot {
            label: "leanproiq@gmail.com".into(),
            key: "kilo-acc-2".into(),
            enabled: true,
        },
        harness_core::keypool::KeySlot {
            label: "miryana963@gmail.com".into(),
            key: "kilo-acc-3".into(),
            enabled: true,
        },
        harness_core::keypool::KeySlot {
            label: "dukezr78@gmail.com".into(),
            key: "kilo-acc-4".into(),
            enabled: true,
        },
    ];
    harness_core::keypool::save_slots_for_env("KILOCODE_API_KEY", &slots).unwrap();

    let err_429_body = r#"{"error":{"message":"Rate limit exceeded: free-models-per-day"}}"#;
    let resp1 = format!(
        "HTTP/1.1 429 Too Many Requests\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{err_429_body}",
        err_429_body.len()
    );
    let text = r#"{"choices":[{"delta":{"content":"Recovered on account 2!"},"finish_reason":null}]}"#;
    let done = r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#;
    let resp2 = sse(&[text, done]);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured_headers = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured_clone = Arc::clone(&captured_headers);
    tokio::spawn(async move {
        for resp in [resp1, resp2] {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            captured_clone
                .lock()
                .await
                .push(String::from_utf8_lossy(&buf[..n]).to_string());
            sock.write_all(resp.as_bytes()).await.unwrap();
            let _ = sock.shutdown().await;
        }
    });

    let base = format!("http://{addr}");
    let mut registry = ToolRegistry::new(true);
    registry.set_cwd(&dir);
    let (_appr_tx, appr_rx) = agent::approval_channel();
    let initial_key =
        harness_core::provider::get_api_key_for_model("kilocode/kilo-auto/free").unwrap();
    assert_eq!(initial_key, "kilo-acc-1");

    let input = LoopInput {
        http: reqwest::Client::new(),
        api_key: initial_key,
        history: vec![Message::user("hello")],
        opts: ChatOptions {
            model_name: Some("kilocode/kilo-auto/free".into()),
            base_url: Some(base),
            ..Default::default()
        },
        registry,
        mcp: Arc::new(Mutex::new(Default::default())),
        approvals: appr_rx,
        subagent: None,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    tokio::spawn(async move {
        let _ = agent::run(input, tx).await;
    });

    let mut rotations = Vec::new();
    let mut answer = String::new();
    while let Some(ev) = rx.recv().await {
        match ev {
            LoopEvent::KeyRotated(msg) => rotations.push(msg),
            LoopEvent::Content(c) => answer.push_str(&c),
            LoopEvent::Finished { .. } => break,
            LoopEvent::Failed(e) => panic!("expected failover to succeed, got failed: {e}"),
            _ => {}
        }
    }

    assert_eq!(answer, "Recovered on account 2!");
    assert_eq!(rotations.len(), 1, "expected 1 key rotation notice");
    assert!(rotations[0].contains("milodule3@gmail.com"));
    assert!(rotations[0].contains("leanproiq@gmail.com"));

    let headers = captured_headers.lock().await;
    assert_eq!(headers.len(), 2);
    assert!(headers[0].contains("kilo-acc-1") || headers[0].to_lowercase().contains("bearer kilo-acc-1"));
    assert!(headers[1].contains("kilo-acc-2") || headers[1].to_lowercase().contains("bearer kilo-acc-2"));

    let summary = harness_core::keypool::pool_summary_for_env("KILOCODE_API_KEY");
    assert_eq!(summary.healthy_count, 3);
    assert_eq!(summary.active_label.as_deref(), Some("leanproiq@gmail.com"));

    std::env::remove_var("AURA_HOME");
    std::env::remove_var("AURA_HARNESS_HOME");
    let _ = std::fs::remove_dir_all(&dir);
}
