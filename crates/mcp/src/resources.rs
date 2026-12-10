//! MCP resources: the document, one layer, one command and the open comments.

use serde_json::{Value, json};

use crate::backend::Backend;

pub const DOC_URI: &str = "cami://document";
pub const COMMANDS_URI: &str = "cami://commands";
pub const COMMENTS_URI: &str = "cami://comments";
pub const NODE_TEMPLATE: &str = "cami://node/{id}";
pub const COMMAND_TEMPLATE: &str = "cami://command/{id}";

pub enum ReadError {
    NotFound(String),
    Backend(String),
}

pub fn list() -> Value {
    json!({"resources": [
        {"uri": DOC_URI, "name": "document", "title": "Active document", "description": "The active document as JSON (current page's layer tree, pages, styles, selection, history), like inspect_document.", "mimeType": "application/json"},
        {"uri": COMMANDS_URI, "name": "commands", "title": "Command catalog", "description": "Every Cami command with label, menu, shortcut and parameter docs.", "mimeType": "application/json"},
        {"uri": COMMENTS_URI, "name": "comments", "title": "Open comments", "description": "Every open comment thread on every page, as JSON (the same objects as comment.list).", "mimeType": "application/json"},
    ]})
}

pub fn templates() -> Value {
    json!({"resourceTemplates": [
        {"uriTemplate": NODE_TEMPLATE, "name": "node", "title": "Layer", "description": "One layer and its children (depth 2) as JSON.", "mimeType": "application/json"},
        {"uriTemplate": COMMAND_TEMPLATE, "name": "command", "title": "Command", "description": "One command's label, menu path, shortcut and parameter docs, e.g. cami://command/layout.add.", "mimeType": "application/json"},
    ]})
}

pub fn read(b: &mut dyn Backend, uri: &str) -> Result<Value, ReadError> {
    let legacy = uri.strip_prefix("figcraft://").map(|tail| format!("cami://{tail}"));
    let uri = legacy.as_deref().unwrap_or(uri);
    if uri == DOC_URI {
        return b.call("document.inspect", json!({"depth": 8})).map_err(ReadError::Backend);
    }
    if uri == COMMANDS_URI {
        return b.call("engine.commands", json!({})).map_err(ReadError::Backend);
    }
    if uri == COMMENTS_URI {
        return b.call("engine.execute", json!({"command": "comment.list", "params": {"page": "all", "filter": "open"}})).map_err(ReadError::Backend);
    }
    if let Some(id) = uri.strip_prefix(figcraft_doc::NodeId::LINK_PREFIX) {
        let Some(id) = figcraft_engine::params::id_of(&Value::String(id.to_string())) else { return Err(ReadError::NotFound(uri.into())) };
        return match b.call("node.get", json!({"id": id.0, "depth": 2})) {
            Ok(Value::Null) => Err(ReadError::NotFound(uri.into())),
            Ok(v) => Ok(v),
            Err(e) if e.contains("no such node") => Err(ReadError::NotFound(uri.into())),
            Err(e) => Err(ReadError::Backend(e)),
        };
    }
    if let Some(id) = uri.strip_prefix("cami://command/") {
        let all = b.call("engine.commands", json!({})).map_err(ReadError::Backend)?;
        return all
            .as_array()
            .and_then(|a| a.iter().find(|c| c.get("id").and_then(Value::as_str) == Some(id)).cloned())
            .ok_or_else(|| ReadError::NotFound(uri.into()));
    }
    Err(ReadError::NotFound(uri.into()))
}
