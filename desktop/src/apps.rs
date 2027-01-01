//! The built-in apps. Each one draws itself into a window.
use crate::ai::{self, Event, Inbox, Servers, WORKERS};
use crate::fs;
use crate::mcp::Server;
use eframe::egui::{self, Color32, RichText};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Default)]
pub struct Editor {
    pub name: String,
    pub text: String,
    status: String,
}

impl Editor {
    pub fn open(&mut self, name: &str) {
        let read = fs::safe_join(&fs::home(), name).and_then(|p| std::fs::read_to_string(p).map_err(|e| e.to_string()));
        match read {
            Ok(t) => {
                self.name = name.into();
                self.text = t;
                self.status = "Opened".into();
            }
            Err(e) => self.status = e,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("file name").desired_width(220.0));
            if ui.button("Save").clicked() {
                let saved = fs::safe_join(&fs::home(), &self.name)
                    .and_then(|p| std::fs::write(p, &self.text).map_err(|e| e.to_string()));
                self.status = saved.map(|_| "Saved".to_string()).unwrap_or_else(|e| e);
            }
            if ui.button("Open").clicked() {
                let name = self.name.clone();
                self.open(&name);
            }
            ui.label(&self.status);
        });
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.text).code_editor().desired_width(f32::INFINITY).desired_rows(20));
        });
    }
}

#[derive(Default)]
pub struct Files {
    dir: String,
    new_name: String,
    status: String,
}

impl Files {
    /// Returns the path of a file the user asked to open.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut open = None;
        let root = fs::home();
        let current = if self.dir.is_empty() { Ok(root.clone()) } else { fs::safe_join(&root, &self.dir) };
        let Ok(current) = current else {
            self.dir.clear();
            return None;
        };
        let join = |name: &str| if self.dir.is_empty() { name.to_string() } else { format!("{}/{name}", self.dir) };
        let mut go = None;
        ui.horizontal(|ui| {
            if ui.button("< Back").clicked() && !self.dir.is_empty() {
                go = Some(self.dir.rsplit_once('/').map_or(String::new(), |x| x.0.to_string()));
            }
            ui.strong(format!("NovaOS/{}", self.dir));
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("new folder").desired_width(180.0));
            if ui.button("Create").clicked() {
                let made = fs::safe_join(&root, &join(&self.new_name))
                    .and_then(|p| std::fs::create_dir(p).map_err(|e| e.to_string()));
                match made {
                    Ok(()) => self.new_name.clear(),
                    Err(e) => self.status = e,
                }
            }
            ui.label(&self.status);
        });
        ui.separator();
        let mut entries: Vec<(bool, String)> = std::fs::read_dir(current)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().into_owned()))
            .collect();
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        egui::ScrollArea::vertical().show(ui, |ui| {
            if entries.is_empty() {
                ui.weak("This folder is empty.");
            }
            for (is_dir, name) in entries {
                let label = if is_dir { format!("[dir]  {name}") } else { format!("        {name}") };
                if ui.selectable_label(false, label).double_clicked() {
                    if is_dir {
                        go = Some(join(&name));
                    } else {
                        open = Some(join(&name));
                    }
                }
            }
        });
        if let Some(d) = go {
            self.dir = d;
        }
        open
    }
}

#[derive(Default)]
pub struct Terminal {
    input: String,
    log: String,
    running: Option<Receiver<String>>,
}

impl Terminal {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.running {
            if let Ok(out) = rx.try_recv() {
                self.log.push_str(&out);
                self.running = None;
            }
        }
        ui.weak("Real system shell, starting in your NovaOS folder. It is not sandboxed.");
        egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).stick_to_bottom(true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&self.log).monospace());
        });
        let enabled = self.running.is_none();
        let edit = egui::TextEdit::singleline(&mut self.input).font(egui::TextStyle::Monospace)
            .hint_text(if enabled { "command" } else { "running..." }).desired_width(f32::INFINITY);
        let res = ui.add_enabled(enabled, edit);
        if res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.input.trim().is_empty() {
            let cmd = std::mem::take(&mut self.input);
            self.log.push_str(&format!("$ {cmd}\n"));
            let (tx, rx) = channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
                let out = std::process::Command::new(shell).arg(flag).arg(cmd)
                    .current_dir(fs::home()).stdin(std::process::Stdio::null()).output();
                let text = match out {
                    Ok(o) => format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
                    Err(e) => format!("{e}\n"),
                };
                let _ = tx.send(text);
                ctx.request_repaint();
            });
            self.running = Some(rx);
            res.request_focus();
        }
    }
}

#[derive(Default)]
pub struct Assistant {
    worker: usize,
    pub input: String,
    log: Vec<(String, String)>,
    history: Vec<Value>,
    inbox: Option<Inbox>,
    pending: Option<(String, Sender<bool>)>,
}

impl Assistant {
    fn poll(&mut self) {
        let Some(rx) = &self.inbox else { return };
        let events: Vec<Event> = rx.try_iter().collect();
        for e in events {
            match e {
                Event::Text(t) => self.log.push((WORKERS[self.worker].0.into(), t)),
                Event::Approve(what, reply) => self.pending = Some((what, reply)),
                Event::Done(h) => {
                    self.history = h;
                    self.inbox = None;
                }
                Event::Error(e) => {
                    self.log.push(("Error".into(), e));
                    self.inbox = None;
                }
            }
        }
    }

    pub fn send(&mut self, ctx: &egui::Context, servers: &Servers) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.inbox.is_some() {
            return;
        }
        self.input.clear();
        self.log.push(("You".into(), text.clone()));
        let mut history = self.history.clone();
        history.push(json!({"role": "user", "content": text}));
        let (tx, rx) = channel();
        let (worker, servers, ctx) = (self.worker, servers.clone(), ctx.clone());
        std::thread::spawn(move || ai::run(worker, history, servers, tx, move || ctx.request_repaint()));
        self.inbox = Some(rx);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, servers: &Servers) {
        self.poll();
        ui.horizontal(|ui| {
            for (i, (name, _)) in WORKERS.iter().enumerate() {
                if ui.add_enabled(self.inbox.is_none(), egui::Button::selectable(self.worker == i, *name)).clicked() && i != self.worker {
                    self.worker = i;
                    self.history.clear();
                    self.log.clear();
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().max_height(ui.available_height() - 90.0).stick_to_bottom(true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (who, text) in &self.log {
                ui.strong(who);
                ui.label(text);
            }
            if self.inbox.is_some() && self.pending.is_none() {
                ui.spinner();
            }
        });
        if let Some((what, reply)) = &self.pending {
            ui.colored_label(Color32::from_rgb(180, 90, 0), format!("Allow this tool call?\n{what}"));
            let mut answer = None;
            ui.horizontal(|ui| {
                if ui.button("Allow once").clicked() {
                    answer = Some(true);
                }
                if ui.button("Deny").clicked() {
                    answer = Some(false);
                }
            });
            if let Some(a) = answer {
                let _ = reply.send(a);
                self.pending = None;
            }
        }
        let res = ui.add(egui::TextEdit::singleline(&mut self.input).hint_text("Ask a worker...").desired_width(f32::INFINITY));
        if res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.send(ui.ctx(), servers);
        }
    }
}

#[derive(Default)]
pub struct Connectors {
    status: String,
    connecting: Option<Receiver<Result<Server, String>>>,
}

const SAMPLE: &str = r#"{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "."]
    }
  }
}
"#;

impl Connectors {
    pub fn ui(&mut self, ui: &mut egui::Ui, servers: &Servers) {
        if let Some(rx) = &self.connecting {
            if let Ok(result) = rx.try_recv() {
                match result {
                    Ok(s) => {
                        self.status = format!("Connected {}", s.name);
                        if let Ok(mut list) = servers.lock() {
                            list.retain(|x| x.name != s.name);
                            list.push(s);
                        }
                    }
                    Err(e) => self.status = e,
                }
                self.connecting = None;
            }
        }
        let path = fs::home().join("mcp.json");
        ui.label(format!("MCP servers are read from {}", path.display()));
        if !path.exists() && ui.button("Create sample mcp.json").clicked() {
            self.status = std::fs::write(&path, SAMPLE).map(|_| "Created".into()).unwrap_or_else(|e| e.to_string());
        }
        let config: Value = std::fs::read_to_string(&path).ok()
            .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // try_lock: a running tool call must not freeze the UI.
        let connected: Option<Vec<(String, usize)>> =
            servers.try_lock().ok().map(|l| l.iter().map(|s| (s.name.clone(), s.tools.len())).collect());
        for (name, spec) in config["mcpServers"].as_object().into_iter().flatten() {
            let command = spec["command"].as_str().unwrap_or_default().to_string();
            let args: Vec<String> = spec["args"].as_array().into_iter().flatten()
                .filter_map(|a| a.as_str().map(String::from)).collect();
            ui.separator();
            ui.strong(name);
            ui.monospace(format!("{command} {}", args.join(" ")));
            let tools = connected.as_ref().and_then(|l| l.iter().find(|x| &x.0 == name)).map(|x| x.1);
            if let Some(n) = tools {
                ui.colored_label(Color32::from_rgb(20, 130, 60), format!("Connected, {n} tools"));
            } else if ui.add_enabled(self.connecting.is_none(), egui::Button::new("Connect")).clicked() {
                let (tx, rx) = channel();
                let (name, ctx) = (name.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let _ = tx.send(Server::connect(&name, &command, &args));
                    ctx.request_repaint();
                });
                self.status = "Connecting...".into();
                self.connecting = Some(rx);
            }
        }
        ui.label(&self.status);
    }
}
