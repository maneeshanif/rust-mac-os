//! AI workers: a tool-use loop over any LLM provider (see the llm crate) plus MCP tools.
//! Every tool call waits for the user to approve it.
use crate::mcp::Server;
use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

pub const WORKERS: [(&str, &str); 4] = [
    ("Assistant", "You are the built-in assistant of the NovaOS desktop. Be concise."),
    ("Coder", "You are a coding worker. Reply with working code and short notes."),
    ("Researcher", "You are a research worker. Separate facts from guesses."),
    ("Writer", "You are a writing worker. Produce clear, ready-to-use text."),
];

pub type Servers = Arc<Mutex<Vec<Server>>>;

pub enum Event {
    Text(String),
    /// Ask the user before running a tool; answer on the sender.
    Approve(String, Sender<bool>),
    Done(Vec<Value>),
    Error(String),
}

/// Tool names must be unique across servers and fit the API's pattern.
fn tool_id(server: usize, name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("s{server}_{clean}").chars().take(64).collect()
}

pub fn run(worker: usize, mut history: Vec<Value>, servers: Servers, tx: Sender<Event>, repaint: impl Fn()) {
    let mut tools = vec![];
    let mut routes = std::collections::HashMap::new();
    if let Ok(list) = servers.lock() {
        for (i, s) in list.iter().enumerate() {
            for t in &s.tools {
                let real = t["name"].as_str().unwrap_or_default().to_string();
                let id = tool_id(i, &real);
                tools.push(json!({"name": id, "description": t["description"].as_str().unwrap_or(""),
                    "input_schema": t["inputSchema"]}));
                routes.insert(id, (s.name.clone(), real));
            }
        }
    }
    let send = |e| {
        let _ = tx.send(e);
        repaint();
    };
    for _ in 0..10 {
        let reply = llm::Config::from_env().and_then(|cfg| llm::chat(&cfg, WORKERS[worker].1, &history, &tools));
        let content = match reply {
            Ok(c) => c,
            Err(e) => return send(Event::Error(e)),
        };
        let mut results = vec![];
        for block in &content {
            if let Some(t) = block["text"].as_str() {
                send(Event::Text(t.into()));
            }
            if block["type"] != "tool_use" {
                continue;
            }
            let id = block["name"].as_str().unwrap_or_default();
            let output = match routes.get(id) {
                None => Err("unknown tool".to_string()),
                Some((server, tool)) => {
                    let (reply, answer) = std::sync::mpsc::channel();
                    send(Event::Approve(format!("{server} / {tool}\n{}", block["input"]), reply));
                    if answer.recv().unwrap_or(false) {
                        let mut list = servers.lock().unwrap_or_else(|e| e.into_inner());
                        match list.iter_mut().find(|s| &s.name == server) {
                            Some(s) => s.call(tool, &block["input"]),
                            None => Err("server disconnected".into()),
                        }
                    } else {
                        Err("The user declined this tool call.".into())
                    }
                }
            };
            let (text, failed) = match output {
                Ok(v) => (v["content"].to_string(), v["isError"] == true),
                Err(e) => (e, true),
            };
            results.push(json!({"type": "tool_result", "tool_use_id": block["id"], "content": text, "is_error": failed}));
        }
        history.push(json!({"role": "assistant", "content": content}));
        if results.is_empty() {
            return send(Event::Done(history));
        }
        history.push(json!({"role": "user", "content": results}));
    }
    send(Event::Error("Stopped after 10 tool rounds.".into()))
}

pub type Inbox = Receiver<Event>;

#[cfg(test)]
mod tests {
    #[test]
    fn tool_ids_are_safe() {
        let id = super::tool_id(1, &"weird.name/with spaces".repeat(5));
        assert!(id.len() <= 64 && id.starts_with("s1_weird_name_with_spaces"));
    }
}
