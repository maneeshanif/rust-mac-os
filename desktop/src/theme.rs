//! Original look: wallpaper and icons are drawn with code, no third-party art.
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Rect, Shape, Stroke, StrokeKind};

pub const BLUE: Color32 = Color32::from_rgb(10, 110, 240);

fn gradient(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.right_bottom(), bottom);
    m.colored_vertex(r.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

pub fn wallpaper(p: &Painter, r: Rect) {
    gradient(p, r, Color32::from_rgb(22, 24, 64), Color32::from_rgb(232, 116, 97));
    // Layered hills.
    for (i, col) in [(92, 58, 120), (62, 44, 100), (36, 30, 72)].iter().enumerate() {
        let base = r.top() + r.height() * (0.62 + 0.1 * i as f32);
        let steps = 64;
        let mut m = Mesh::default();
        let color = Color32::from_rgb(col.0, col.1, col.2);
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let y = base + (t * 7.0 + i as f32 * 2.1).sin() * 34.0;
            let x = r.left() + t * r.width();
            m.colored_vertex(pos2(x, y), color);
            m.colored_vertex(pos2(x, r.bottom()), color);
            if s > 0 {
                let n = s as u32 * 2;
                m.add_triangle(n - 2, n - 1, n);
                m.add_triangle(n - 1, n + 1, n);
            }
        }
        p.add(Shape::mesh(m));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Files,
    Terminal,
    Code,
    Assistant,
    Connectors,
}

pub const KINDS: [Kind; 5] = [Kind::Files, Kind::Code, Kind::Terminal, Kind::Assistant, Kind::Connectors];

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Files => "Files",
            Kind::Terminal => "Terminal",
            Kind::Code => "Code",
            Kind::Assistant => "AI Workers",
            Kind::Connectors => "Connectors",
        }
    }
}

pub fn icon(p: &Painter, r: Rect, kind: Kind) {
    let s = r.width();
    let bg = match kind {
        Kind::Files => Color32::from_rgb(54, 150, 240),
        Kind::Terminal => Color32::from_rgb(32, 34, 40),
        Kind::Code => Color32::from_rgb(35, 160, 130),
        Kind::Assistant => Color32::from_rgb(132, 82, 235),
        Kind::Connectors => Color32::from_rgb(240, 138, 40),
    };
    p.rect_filled(r, s * 0.23, bg);
    p.rect_stroke(r, s * 0.23, Stroke::new(1.0, Color32::from_white_alpha(60)), StrokeKind::Inside);
    let c = r.center();
    let white = Color32::WHITE;
    let pen = Stroke::new(s * 0.07, white);
    let at = |x: f32, y: f32| pos2(r.left() + s * x, r.top() + s * y);
    let label = |t: &str, size: f32| {
        p.text(c, Align2::CENTER_CENTER, t, FontId::monospace(s * size), white);
    };
    match kind {
        Kind::Files => {
            p.rect_filled(Rect::from_min_max(at(0.18, 0.27), at(0.48, 0.42)), s * 0.04, white);
            p.rect_filled(Rect::from_min_max(at(0.18, 0.35), at(0.82, 0.74)), s * 0.06, white);
        }
        Kind::Terminal => label(">_", 0.42),
        Kind::Code => label("{ }", 0.36),
        Kind::Assistant => {
            let k = s * 0.3;
            let n = k * 0.24;
            let pts = vec![c + vec2(0.0, -k), c + vec2(n, -n), c + vec2(k, 0.0), c + vec2(n, n),
                c + vec2(0.0, k), c + vec2(-n, n), c + vec2(-k, 0.0), c + vec2(-n, -n)];
            // Draw the four-point star as triangles (it is not convex).
            for i in 0..8 {
                p.add(Shape::convex_polygon(vec![c, pts[i], pts[(i + 1) % 8]], white, Stroke::NONE));
            }
        }
        Kind::Connectors => {
            p.line_segment([at(0.3, 0.7), at(0.7, 0.3)], pen);
            p.circle_filled(at(0.3, 0.7), s * 0.13, white);
            p.circle_filled(at(0.7, 0.3), s * 0.13, white);
        }
    }
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 7.0);
        style.visuals.window_corner_radius = 12.into();
        style.visuals.selection.bg_fill = BLUE;
        style.visuals.selection.stroke.color = Color32::WHITE;
    });
}
