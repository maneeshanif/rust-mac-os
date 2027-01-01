//! Minimal MCP client over stdio (newline-delimited JSON-RPC 2.0).
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

pub struct Server {
    pub name: String,
    pub tools: Vec<Value>,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
}

impl Server {
    pub fn connect(name: &str, command: &str, args: &[String]) -> Result<Self, String> {
        let mut child = Command::new(command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start {command}: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut s = Server { name: name.into(), tools: vec![], child, stdin, lines, next_id: 0 };
        s.request("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "NovaOS", "version": env!("CARGO_PKG_VERSION")}}))?;
        s.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        let mut cursor: Option<String> = None;
        loop {
            let params = cursor.as_ref().map_or(json!({}), |c| json!({"cursor": c}));
            let page = s.request("tools/list", params)?;
            s.tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
            cursor = page["nextCursor"].as_str().map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        Ok(s)
    }

    pub fn call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        self.request("tools/call", json!({"name": tool, "arguments": args}))
    }

    fn send(&mut self, msg: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{msg}").and_then(|_| self.stdin.flush()).map_err(|e| e.to_string())
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self.lines.recv_timeout(left).map_err(|e| format!("{method}: {e}"))?;
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            // Skip notifications and server-initiated requests.
            if v["id"].as_u64() != Some(id) || v.get("method").is_some() {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(err["message"].as_str().unwrap_or("MCP error").into());
            }
            return Ok(v["result"].clone());
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn handshake_list_and_call() {
        let script = r#"
read a; echo '{"jsonrpc":"2.0","id":1,"result":{}}'
read b; read c; echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"ping","inputSchema":{"type":"object"}}]}}'
read d; echo '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"pong"}]}}'
"#;
        let mut s = Server::connect("fake", "sh", &["-c".into(), script.into()]).unwrap();
        assert_eq!(s.tools[0]["name"], "ping");
        assert_eq!(s.call("ping", &json!({})).unwrap()["content"][0]["text"], "pong");
    }
}
