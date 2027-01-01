//! Runs on your PC. Connects the kernel's second serial port to any LLM.
//! Protocol: kernel sends "ASK <prompt>\n"; reply is plain text ended by 0x04.
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

fn main() {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:4555".into());
    let mut stream = match TcpStream::connect(&addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Cannot reach the VM at {addr}: {e}. Start the OS first.");
            std::process::exit(1);
        }
    };
    println!("Bridge connected to {addr}");
    let reader = BufReader::new(stream.try_clone().expect("clone socket"));
    let mut history = vec![];
    for line in reader.lines().map_while(Result::ok) {
        let Some(prompt) = line.strip_prefix("ASK ") else { continue };
        println!("> {prompt}");
        history.push(json!({"role": "user", "content": prompt}));
        let reply = llm::Config::from_env().and_then(|c| {
            llm::chat(&c, "You are the assistant inside NovaOS. Answer briefly in plain ASCII.", &history, &[])
        });
        let text = match reply {
            Ok(blocks) => {
                history.push(json!({"role": "assistant", "content": blocks}));
                blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n")
            }
            Err(e) => {
                history.pop();
                format!("Error: {e}")
            }
        };
        let safe: String = text.chars().filter(|c| *c == '\n' || (' '..='~').contains(c)).take(3000).collect();
        if write!(stream, "{safe}\x04").is_err() {
            break;
        }
    }
}
