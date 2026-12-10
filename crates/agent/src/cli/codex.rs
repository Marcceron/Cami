//! The installed Codex account's model catalogue, using its supported app-server protocol.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub(super) fn models(program: &Path, cancel: &AtomicBool) -> Result<Vec<String>, String> {
    let mut child = super::process_command(program)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't start the Codex model catalogue: {}", e.kind()))?;
    let input = child.stdin.take();
    let output = child.stdout.take();
    if let Some(mut errors) = child.stderr.take() {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut errors, &mut std::io::sink());
        });
    }
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let result = match (input, output) {
            (Some(mut input), Some(output)) => catalogue(&mut BufReader::new(output), &mut input),
            _ => Err("Codex did not open its model catalogue".into()),
        };
        let _ = tx.send(result);
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let result = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err("Codex model lookup cancelled".into());
        }
        if Instant::now() >= deadline {
            break Err("Codex model lookup timed out; check the connection and refresh the model list".into());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => break result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Err("Codex closed its model catalogue".into()),
        }
    };
    super::stop(&mut child, program);
    result
}

fn send(input: &mut impl Write, message: Value) -> Result<(), String> {
    writeln!(input, "{message}").and_then(|()| input.flush()).map_err(|e| format!("can't ask Codex for its models: {}", e.kind()))
}

fn response(output: &mut impl BufRead, id: u64) -> Result<Value, String> {
    loop {
        let mut line = String::new();
        if output.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("Codex closed its model catalogue".into());
        }
        if line.len() > 2_000_000 {
            return Err("Codex model catalogue is too large".into());
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
        if value.get("id").and_then(Value::as_u64) != Some(id) {
            continue;
        }
        if value.get("error").is_some() {
            return Err("Codex could not list models; check its sign-in and refresh the model list".into());
        }
        return value.get("result").cloned().ok_or_else(|| "Codex returned no model catalogue".into());
    }
}

fn catalogue(output: &mut impl BufRead, input: &mut impl Write) -> Result<Vec<String>, String> {
    send(
        input,
        json!({"id":0,"method":"initialize","params":{"clientInfo":{"name":"figcraft","version":env!("CARGO_PKG_VERSION")},"capabilities":{}}}),
    )?;
    response(output, 0)?;
    send(input, json!({"method":"initialized","params":{}}))?;
    let mut cursor = Value::Null;
    let mut models = Vec::new();
    for id in 1..=20 {
        send(input, json!({"id":id,"method":"model/list","params":{"limit":100,"includeHidden":false,"cursor":cursor}}))?;
        let result = response(output, id)?;
        let data = result.get("data").and_then(Value::as_array).ok_or_else(|| "Codex returned an invalid model catalogue".to_string())?;
        for entry in data {
            if entry.get("hidden").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(model) = entry.get("model").or_else(|| entry.get("id")).and_then(Value::as_str).filter(|m| !m.trim().is_empty())
                && !models.iter().any(|m| m == model)
            {
                models.push(model.to_string());
            }
        }
        let next = result.get("nextCursor").cloned().unwrap_or(Value::Null);
        if next.is_null() {
            return if models.is_empty() { Err("Codex listed no available models".into()) } else { Ok(models) };
        }
        if next == cursor {
            return Err("Codex repeated a model catalogue page".into());
        }
        cursor = next;
    }
    Err("Codex model catalogue has too many pages".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_come_from_the_account_with_pagination_and_hidden_entries_removed() {
        let replies = b"{\"id\":0,\"result\":{}}\n{\"method\":\"notice\"}\n{\"id\":1,\"result\":{\"data\":[{\"model\":\"sol\"},{\"model\":\"hidden\",\"hidden\":true}],\"nextCursor\":\"more\"}}\n{\"id\":2,\"result\":{\"data\":[{\"model\":\"astra\"},{\"model\":\"sol\"}],\"nextCursor\":null}}\n";
        let mut written = Vec::new();
        assert_eq!(catalogue(&mut &replies[..], &mut written).unwrap(), ["sol", "astra"]);
        let messages: Vec<Value> = String::from_utf8(written).unwrap().lines().map(|s| serde_json::from_str(s).unwrap()).collect();
        assert_eq!(messages[1]["method"], "initialized");
        assert_eq!(messages[3]["params"]["cursor"], "more");
    }

    #[test]
    fn a_failed_catalogue_is_not_reported_as_an_empty_model_list() {
        assert!(catalogue(&mut &b"{\"id\":0,\"error\":{\"message\":\"sign in\"}}\n"[..], &mut Vec::new()).is_err());
    }
}
