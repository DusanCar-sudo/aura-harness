//! ChatGPT subscription requests use Aura Code's OAuth and Responses transport.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::api::{
    normalize_parameters, parse_stream_chunk, ChatOptions, Message, StreamEvent,
    STREAM_IDLE_TIMEOUT,
};
use crate::config::{aura_home, home_dir};
use crate::error::{Error, Result};

pub fn aura_command(name: &str) -> Command {
    let local = home_dir().join(".local/bin").join(name);
    Command::new(if local.is_file() {
        local
    } else {
        PathBuf::from(name)
    })
}

pub fn account_labels() -> Vec<String> {
    let mut labels: Vec<_> = std::fs::read_dir(aura_home().join("accounts/codex"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()?.to_str()? == "json"
                && entry.file_type().ok()?.is_file()
                && has_login(&path)
            {
                Some(path.file_stem()?.to_str()?.to_owned())
            } else {
                None
            }
        })
        .collect();
    labels.sort();
    labels
}

pub fn has_login_account() -> bool {
    let codex_home = std::env::var_os("CODEX_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".codex"));
    !account_labels().is_empty() || has_login(&codex_home.join("auth.json"))
}

fn has_login(path: &Path) -> bool {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|config| {
            ["access_token", "refresh_token"].iter().any(|key| {
                config["tokens"][key]
                    .as_str()
                    .is_some_and(|token| !token.is_empty())
            })
        })
}

pub(crate) fn stream_chat(
    messages: Vec<Message>,
    mut opts: ChatOptions,
) -> mpsc::Receiver<Result<StreamEvent>> {
    let (tx, rx) = mpsc::channel(256);
    tokio::spawn(async move {
        for tool in &mut opts.tools {
            tool.parameters = normalize_parameters(std::mem::take(&mut tool.parameters));
        }
        let request = json!({
            "model": opts.model_name,
            "effort": opts.effort,
            "max_tokens": opts.max_tokens,
            "messages": messages,
            "tools": opts.tools,
        });
        let result = tokio::select! {
            _ = tx.closed() => return,
            result = run_bridge(request, &tx) => result,
        };
        if let Err(error) = result {
            let _ = tx.send(Err(error)).await;
        }
    });
    rx
}

async fn run_bridge(request: Value, tx: &mpsc::Sender<Result<StreamEvent>>) -> Result<()> {
    let mut child = aura_command("aura-codex-bridge")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| bridge_error(format!("Could not start Aura Code's ChatGPT provider. Install or update Aura Code. ({error})")))?;

    let mut input = child.stdin.take().expect("piped stdin");
    input.write_all(request.to_string().as_bytes()).await?;
    drop(input);

    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    while let Some(line) = timeout(STREAM_IDLE_TIMEOUT, lines.next_line())
        .await
        .map_err(|_| bridge_error("Aura Code's ChatGPT provider stopped responding."))??
    {
        for event in parse_stream_chunk(&line)? {
            let done = matches!(event, StreamEvent::Done { .. });
            if tx.send(Ok(event)).await.is_err() || done {
                return Ok(());
            }
        }
    }

    Err(bridge_error(
        "Aura Code's ChatGPT provider exited before finishing the request.",
    ))
}

fn bridge_error(message: impl Into<String>) -> Error {
    Error::Api {
        status: 0,
        message: message.into(),
    }
}
