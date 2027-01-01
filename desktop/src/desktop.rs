//! Menu bar, dock with magnification, animated windows and the command bar.
use crate::ai::Servers;
use crate::apps::{Assistant, Connectors, Editor, Files, Terminal};
use crate::theme::{self, Kind, KINDS};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind};

const BAR: f32 = 28.0;
const ANIM: f32 = 0.28;

struct Window {
    kind: Kind,
    /// Target visibility; `shown` eases towards it.
    open: bool,
    minimized: bool,
    shown: f32,
    zoomed: bool,
    rect: Rect,
}

pub struct Desktop {
    windows: Vec<Window>,
    front: Option<Kind>,
    files: Files,
    editor: Editor,
    terminal: Terminal,
    assistant: Assistant,
    connectors: Connectors,
    servers: Servers,
    spotlight: Option<String>,
}

impl Desktop {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let windows = KINDS.iter().enumerate().map(|(i, &kind)| {
            let min = pos2(90.0 + 60.0 * i as f32, 70.0 + 34.0 * i as f32);
            Window { kind, open: false, minimized: false, shown: 0.0, zoomed: false, rect: Rect::from_min_size(min, vec2(640.0, 430.0)) }
        }).collect();
        let mut d = Desktop { windows, front: None, files: Default::default(), editor: Default::default(),
            terminal: Default::default(), assistant: Default::default(), connectors: Default::default(),
            servers: Default::default(), spotlight: None };
        d.show_app(Kind::Assistant);
        d
    }

    fn show_app(&mut self, kind: Kind) {
        if let Some(w) = self.windows.iter_mut().find(|w| w.kind == kind) {
            w.open = true;
            w.minimized = false;
            self.front = Some(kind);
        }
    }

    fn menu_bar(&mut self, ui: &egui::Ui, screen: Rect) {
        egui::Area::new(Id::unique("menubar")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ui.ctx(), |ui| {
            let r = Rect::from_min_size(screen.min, vec2(screen.width(), BAR));
            ui.painter().rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(245, 245, 250, 225));
            ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 3.0))), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.menu_button("Nova", |ui| {
                        if ui.button("Search (Ctrl+K)").clicked() {
                            self.spotlight = Some(String::new());
                            ui.close();
                        }
                        if ui.button("Shut Down").clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    ui.strong(self.front.map_or("Desktop", Kind::title));
                    ui.menu_button("Window", |ui| {
                        for kind in KINDS {
                            if ui.button(kind.title()).clicked() {
                                self.show_app(kind);
                                ui.close();
                            }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                        // NOVA_TZ is the offset from UTC in hours, e.g. 5 for Karachi.
                        let tz: f64 = std::env::var("NOVA_TZ").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        let local = (secs as i64 + (tz * 3600.0) as i64).rem_euclid(86400);
                        ui.label(format!("{:02}:{:02}", local / 3600, local / 60 % 60));
                        if ui.button("Search").clicked() {
                            self.spotlight = Some(String::new());
                        }
                    });
                });
            });
        });
    }

    /// Draws the dock and returns each icon's centre for window animations.
    fn dock(&mut self, ui: &egui::Ui, screen: Rect) -> Vec<(Kind, egui::Pos2)> {
        let (base, gap) = (52.0, 12.0);
        let width = KINDS.len() as f32 * (base + gap) + gap;
        let tray = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 44.0), vec2(width, base + 20.0));
        let mut centres = vec![];
        let mut clicked = None;
        egui::Area::new(Id::unique("dock")).order(egui::Order::Foreground).fixed_pos(tray.min - vec2(0.0, 40.0)).show(ui.ctx(), |ui| {
            let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|p| tray.expand(30.0).contains(*p));
            ui.painter().rect_filled(tray, 20.0, Color32::from_rgba_unmultiplied(255, 255, 255, 90));
            ui.painter().rect_stroke(tray, 20.0, Stroke::new(1.0, Color32::from_white_alpha(110)), StrokeKind::Inside);
            for (i, &kind) in KINDS.iter().enumerate() {
                let x = tray.left() + gap + base / 2.0 + i as f32 * (base + gap);
                let near = mouse.map_or(0.0, |m| (1.0 - (m.x - x).abs() / 130.0).max(0.0));
                let size = base * (1.0 + 0.55 * ui.ctx().animate_value_with_time(Id::unique(("mag", i)), near, 0.08));
                let r = Rect::from_min_size(pos2(x - size / 2.0, tray.bottom() - 12.0 - size), vec2(size, size));
                let res = ui.interact(r, Id::unique(("dock", i)), Sense::click()).on_hover_text(kind.title());
                theme::icon(ui.painter(), r, kind);
                if self.windows.iter().any(|w| w.kind == kind && w.open) {
                    ui.painter().circle_filled(pos2(x, tray.bottom() - 6.0), 2.5, Color32::WHITE);
                }
                if res.clicked() {
                    clicked = Some(kind);
                }
                centres.push((kind, r.center()));
            }
        });
        if let Some(k) = clicked {
            self.show_app(k);
        }
        centres
    }

    fn windows(&mut self, ui: &egui::Ui, screen: Rect, dock: &[(Kind, egui::Pos2)]) {
        let ctx = ui.ctx().clone();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let usable = Rect::from_min_max(screen.min + vec2(0.0, BAR), screen.max - vec2(0.0, 92.0));
        let mut open_file = None;
        for i in 0..self.windows.len() {
            let w = &mut self.windows[i];
            let target = if w.open && !w.minimized { 1.0 } else { 0.0 };
            if w.shown != target {
                w.shown = if target > w.shown { (w.shown + dt / ANIM).min(1.0) } else { (w.shown - dt / ANIM).max(0.0) };
                ctx.request_repaint();
            }
            let kind = w.kind;
            if w.shown <= 0.0 {
                continue;
            }
            let rect = if w.zoomed { usable } else { w.rect };
            if w.shown < 1.0 {
                // Fly between the dock icon and the window.
                let t = 1.0 - (1.0 - w.shown).powi(3);
                let from = dock.iter().find(|d| d.0 == kind).map_or(screen.center_bottom(), |d| d.1);
                let centre = from + (rect.center() - from) * t;
                let ghost = Rect::from_center_size(centre, rect.size() * (0.08 + 0.92 * t));
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique(("ghost", i))));
                painter.rect_filled(ghost, 12.0, Color32::from_rgba_unmultiplied(248, 248, 250, (235.0 * t) as u8));
                continue;
            }
            let (zoomed, mut close, mut minimize, mut zoom) = (w.zoomed, false, false, false);
            let mut window = egui::Window::new(kind.title()).id(Id::unique(("win", i))).title_bar(false).resizable(false)
                .constrain_to(usable).default_pos(w.rect.min).fixed_size(rect.size() - vec2(24.0, 24.0));
            if zoomed {
                window = window.current_pos(usable.min);
            }
            let size = rect.size() - vec2(24.0, 24.0);
            let shown = window.show(&ctx, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                let (bar, _) = ui.allocate_exact_size(vec2(size.x, 22.0), Sense::hover());
                let lights = [(Color32::from_rgb(255, 95, 87), "x"), (Color32::from_rgb(254, 188, 46), "-"), (Color32::from_rgb(40, 200, 64), "+")];
                for (n, (color, glyph)) in lights.iter().enumerate() {
                    let c = pos2(bar.left() + 8.0 + 20.0 * n as f32, bar.center().y);
                    let res = ui.interact(Rect::from_center_size(c, vec2(16.0, 16.0)), Id::unique(("light", i, n)), Sense::click());
                    ui.painter().circle_filled(c, 6.5, *color);
                    if res.hovered() {
                        ui.painter().text(c, Align2::CENTER_CENTER, glyph, FontId::monospace(11.0), Color32::BLACK);
                    }
                    if res.clicked() {
                        match n { 0 => close = true, 1 => minimize = true, _ => zoom = true }
                    }
                }
                ui.painter().text(bar.center(), Align2::CENTER_CENTER, kind.title(), FontId::proportional(14.0), Color32::from_gray(50));
                ui.separator();
                match kind {
                    Kind::Files => open_file = self.files.ui(ui),
                    Kind::Code => self.editor.ui(ui),
                    Kind::Terminal => self.terminal.ui(ui),
                    Kind::Assistant => self.assistant.ui(ui, &self.servers),
                    Kind::Connectors => self.connectors.ui(ui, &self.servers),
                }
            });
            if let Some(res) = shown {
                if !zoomed {
                    w.rect = Rect::from_min_size(res.response.rect.min, w.rect.size());
                }
                if res.response.contains_pointer() && ctx.input(|i| i.pointer.any_pressed()) {
                    self.front = Some(kind);
                }
                if self.front == Some(kind) {
                    ctx.move_to_top(res.response.layer_id);
                }
            }
            if close {
                w.open = false;
            }
            if minimize {
                w.minimized = true;
            }
            if zoom {
                w.zoomed = !w.zoomed;
            }
            if (close || minimize) && self.front == Some(kind) {
                self.front = None;
            }
        }
        if let Some(name) = open_file {
            self.editor.open(&name);
            self.show_app(Kind::Code);
        }
    }

    /// Ctrl/Cmd+K: open an app by name, or send anything else to an AI worker.
    fn spotlight(&mut self, ui: &egui::Ui) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            self.spotlight = match self.spotlight { Some(_) => None, None => Some(String::new()) };
        }
        let Some(mut query) = self.spotlight.take() else { return };
        let mut keep = true;
        egui::Area::new(Id::unique("spotlight")).order(egui::Order::Tooltip).anchor(Align2::CENTER_TOP, vec2(0.0, 150.0)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(520.0);
                let res = ui.add(egui::TextEdit::singleline(&mut query).hint_text("Open an app or ask AI...")
                    .font(FontId::proportional(20.0)).desired_width(f32::INFINITY));
                let q = query.trim().to_lowercase();
                let hit = KINDS.into_iter().find(|k| !q.is_empty() && k.title().to_lowercase().starts_with(&q));
                ui.weak(match hit {
                    Some(k) => format!("Enter: open {}", k.title()),
                    None => "Enter: ask AI    Esc: close".into(),
                });
                if res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    match hit {
                        Some(k) => self.show_app(k),
                        None if !q.is_empty() => {
                            self.assistant.input = query.clone();
                            self.assistant.send(ui.ctx(), &self.servers);
                            self.show_app(Kind::Assistant);
                        }
                        None => {}
                    }
                    keep = false;
                } else {
                    res.request_focus();
                }
            });
        });
        if keep && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.spotlight = Some(query);
        }
    }
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let screen = ui.ctx().content_rect();
        theme::wallpaper(ui.painter(), screen);
        self.menu_bar(ui, screen);
        let dock = self.dock(ui, screen);
        self.windows(ui, screen, &dock);
        self.spotlight(ui);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }
}
