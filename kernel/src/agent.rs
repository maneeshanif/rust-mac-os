//! The AI side of the kernel: any OpenAI-compatible server over the network,
//! otherwise the serial bridge. The model may propose one command; the user decides.
use crate::{fs, net::Net};
use alloc::{format, string::{String, ToString}, vec::Vec};
use serde_json::{json, Value};

const SYSTEM: &str = "You are the assistant inside NovaOS. Answer briefly in plain ASCII. \
If doing the task needs the OS, end with exactly one line 'RUN: <command>'. \
Commands: ls, cat <file>, write <file> <text>, mkdir <dir>, mem, ps, run <hello|count|spin|crash>, kill <pid>.";

/// Resolves ".", ".." and extra slashes against the root, the same way the shell does.
pub fn resolve(base: &str, name: &str) -> String {
    let mut parts: Vec<&str> = if name.starts_with('/') { Vec::new() } else { base.split('/').filter(|p| !p.is_empty()).collect() };
    for p in name.split('/') {
        match p { "" | "." => {} ".." => { parts.pop(); } _ => parts.push(p) }
    }
    parts.join("/")
}

/// Commands the model is allowed to propose. Nothing destructive. Paths are
/// checked after resolution, and proposals always run from the root folder.
pub fn allowed(cmd: &str) -> bool {
    let mut words = cmd.split(' ');
    let (verb, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let target = resolve("", path);
    // A pipe or redirect would let a harmless verb write anywhere.
    if verb != "write" && cmd.contains(['|', '>']) { return false; }
    matches!(verb, "ls" | "cat" | "write" | "mkdir" | "mem" | "ps" | "run" | "kill")
        && !(matches!(verb, "write" | "mkdir") && (target == "system" || target.starts_with("system/")))
}

pub fn setting(name: &str) -> String {
    fs::read(&format!("system/{name}")).map(|v| String::from_utf8_lossy(&v).trim().to_string()).unwrap_or_default()
}

#[derive(Default)]
pub struct Agent { history: Vec<Value> }

impl Agent {
    /// Sends over the network if an address is configured. Ok(false) means use the bridge.
    pub fn ask(&mut self, net: Option<&mut Net>, prompt: &str) -> Result<bool, &'static str> {
        let (url, model) = (setting("ai_url"), setting("ai_model"));
        if url.is_empty() { return Ok(false); }
        if model.is_empty() { return Err("set a model first: ai model <name>"); }
        let net = net.ok_or("no supported network card")?;
        let mut messages = alloc::vec![json!({"role": "system", "content": SYSTEM})];
        messages.extend(self.history.iter().cloned());
        messages.push(json!({"role": "user", "content": prompt}));
        net.post(&url, "/chat/completions", &json!({"model": model, "messages": messages, "stream": false}).to_string())?;
        self.history.push(json!({"role": "user", "content": prompt}));
        let extra = self.history.len().saturating_sub(12);
        self.history.drain(..extra);
        Ok(true)
    }

    pub fn reply(&mut self, body: Result<Vec<u8>, String>) -> String {
        let text = body.and_then(|b| {
            let v: Value = serde_json::from_slice(&b).map_err(|_| "server sent something that is not JSON".to_string())?;
            v["choices"][0]["message"]["content"].as_str().map(String::from).ok_or_else(|| "reply had no text".into())
        });
        match text {
            Ok(t) => {
                self.history.push(json!({"role": "assistant", "content": t}));
                t
            }
            Err(e) => { self.history.pop(); format!("Error: {e}") }
        }
    }
}
