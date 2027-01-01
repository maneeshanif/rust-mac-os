//! Provider-neutral chat client. Callers use one message shape (content blocks:
//! text, tool_use, tool_result); this crate translates it for each provider.
//!
//! NOVA_PROVIDER  anthropic (default) | openai (any OpenAI-compatible server)
//! NOVA_MODEL     model name (required for openai)
//! NOVA_BASE_URL  e.g. http://localhost:11434/v1 for Ollama
//! NOVA_API_KEY   key for that server
use serde_json::{json, Value};

pub struct Config {
    pub openai: bool,
    pub base: String,
    pub model: String,
    pub key: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let provider = var("NOVA_PROVIDER").unwrap_or_else(|| "anthropic".into());
        let openai = match provider.as_str() {
            "anthropic" => false,
            "openai" => true,
            other => return Err(format!("NOVA_PROVIDER must be anthropic or openai, not '{other}'")),
        };
        let custom = var("NOVA_BASE_URL");
        // A vendor key is only picked up for that vendor's own address.
        let vendor = if openai { "OPENAI_API_KEY" } else { "ANTHROPIC_API_KEY" };
        let key = var("NOVA_API_KEY").or_else(|| if custom.is_none() { var(vendor) } else { None });
        let base = custom.unwrap_or_else(|| {
            if openai { "https://api.openai.com/v1" } else { "https://api.anthropic.com/v1" }.into()
        });
        let model = match var("NOVA_MODEL") {
            Some(m) => m,
            None if !openai => "claude-sonnet-5-6".into(),
            None => return Err("Set NOVA_MODEL for the openai provider.".into()),
        };
        Ok(Config { openai, base: base.trim_end_matches('/').into(), model, key })
    }
}

/// One model turn. Returns content blocks (text and tool_use).
pub fn chat(cfg: &Config, system: &str, messages: &[Value], tools: &[Value]) -> Result<Vec<Value>, String> {
    let (url, body) = if cfg.openai {
        (format!("{}/chat/completions", cfg.base), openai_request(&cfg.model, system, messages, tools))
    } else {
        let mut b = json!({"model": cfg.model, "max_tokens": 4096, "system": system, "messages": messages});
        if !tools.is_empty() {
            b["tools"] = json!(tools);
        }
        (format!("{}/messages", cfg.base), b)
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(180)))
        .build()
        .into();
    let mut req = agent.post(&url).header("content-type", "application/json");
    if let Some(key) = &cfg.key {
        req = if cfg.openai {
            req.header("authorization", &format!("Bearer {key}"))
        } else {
            req.header("x-api-key", key)
        };
    }
    if !cfg.openai {
        req = req.header("anthropic-version", "2023-06-01");
    }
    let mut res = req.send(body.to_string()).map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| format!("HTTP {status}: {text}"))?;
    if !status.is_success() {
        return Err(v["error"]["message"].as_str().unwrap_or(&text).into());
    }
    if cfg.openai {
        openai_response(&v)
    } else {
        v["content"].as_array().cloned().ok_or_else(|| "reply had no content".into())
    }
}

fn openai_request(model: &str, system: &str, messages: &[Value], tools: &[Value]) -> Value {
    let mut out = vec![json!({"role": "system", "content": system})];
    for m in messages {
        let Some(blocks) = m["content"].as_array() else {
            out.push(m.clone());
            continue;
        };
        let text: String = blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
        let calls: Vec<Value> = blocks
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .map(|b| json!({"id": b["id"], "type": "function",
                "function": {"name": b["name"], "arguments": b["input"].to_string()}}))
            .collect();
        if m["role"] == "assistant" {
            let mut a = json!({"role": "assistant", "content": text});
            if !calls.is_empty() {
                a["tool_calls"] = json!(calls);
            }
            out.push(a);
        } else {
            for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
                out.push(json!({"role": "tool", "tool_call_id": b["tool_use_id"], "content": b["content"]}));
            }
            if !text.is_empty() {
                out.push(json!({"role": "user", "content": text}));
            }
        }
    }
    let mut body = json!({"model": model, "messages": out});
    if !tools.is_empty() {
        body["tools"] = tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t["name"],
                "description": t["description"], "parameters": t["input_schema"]}}))
            .collect();
    }
    body
}

fn openai_response(v: &Value) -> Result<Vec<Value>, String> {
    let msg = &v["choices"][0]["message"];
    if !msg.is_object() {
        return Err("reply had no message".into());
    }
    let mut blocks = vec![];
    if let Some(t) = msg["content"].as_str().filter(|t| !t.is_empty()) {
        blocks.push(json!({"type": "text", "text": t}));
    }
    for c in msg["tool_calls"].as_array().into_iter().flatten() {
        let args = c["function"]["arguments"].as_str().unwrap_or("{}");
        // Never run a tool with arguments the model garbled.
        let input: Value = serde_json::from_str(args).map_err(|e| format!("bad tool arguments: {e}"))?;
        blocks.push(json!({"type": "tool_use", "id": c["id"], "name": c["function"]["name"], "input": input}));
    }
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_tool_round_trip() {
        let messages = [
            json!({"role": "user", "content": "hi"}),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "a", "name": "ping", "input": {"n": 1}}]}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "a", "content": "pong"}]}),
        ];
        let tools = [json!({"name": "ping", "description": "", "input_schema": {"type": "object"}})];
        let r = openai_request("m", "sys", &messages, &tools);
        assert_eq!(r["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"n\":1}");
        assert_eq!(r["messages"][3]["role"], "tool");
        assert_eq!(r["tools"][0]["function"]["name"], "ping");
    }

    #[test]
    fn parses_reply_and_rejects_bad_arguments() {
        let ok = json!({"choices": [{"message": {"content": "x", "tool_calls":
            [{"id": "1", "function": {"name": "f", "arguments": "{}"}}]}}]});
        assert_eq!(openai_response(&ok).unwrap().len(), 2);
        let bad = json!({"choices": [{"message": {"tool_calls":
            [{"id": "1", "function": {"name": "f", "arguments": "{"}}]}}]});
        assert!(openai_response(&bad).is_err());
    }
}
