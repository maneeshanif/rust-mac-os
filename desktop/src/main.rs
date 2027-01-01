mod ai;
mod apps;
mod desktop;
mod fs;
mod mcp;
mod theme;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("NovaOS"),
        ..Default::default()
    };
    eframe::run_native("NovaOS", options, Box::new(|cc| Ok(Box::new(desktop::Desktop::new(&cc.egui_ctx)))))
}
