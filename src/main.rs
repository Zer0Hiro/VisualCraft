//! VisualCraft: a lightweight, modern diagram editor.
// Release builds on Windows open no console window beside the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod catalog;
mod interop;
mod layout;
mod model;
mod pinch;
mod render;
mod sample;
mod shapes;
mod update;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let mut screenshot = None;
    let mut open = None;
    let mut diagram: Option<String> = None;
    let mut dark = false;
    let mut find: Option<String> = None;
    let mut text_pane: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => screenshot = args.next().map(PathBuf::from),
            "--diagram" => diagram = args.next(),
            "--dark" => dark = true,
            "--find" => find = args.next(),
            "--text-pane" => text_pane = args.next(),
            "-h" | "--help" => {
                println!("visualcraft [project.vcraft] [--diagram NAME (* and ? allowed)] [--dark] [--find TEXT] [--text-pane mermaid|plantuml] [--screenshot out.png]");
                return Ok(());
            }
            _ => open = Some(PathBuf::from(a)),
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("VisualCraft")
        .with_app_id("visualcraft")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([900.0, 560.0]);
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("VisualCraft", options, Box::new(move |cc| {
        let mut app = app::App::new(screenshot, open);
        if dark {
            app.dark = true;
        }
        if let Some(name) = &diagram {
            if !app.show_diagram(name) {
                eprintln!("Diagram \"{name}\" not found.");
            }
        }
        if let Some(text) = &find {
            app.open_find(text);
        }
        if let Some(lang) = &text_pane {
            app.open_text_pane(lang);
        }
        app.pinch = pinch::start(cc);
        app.start_update_check(&cc.egui_ctx);
        // Ctrl + and Ctrl - zoom the diagram; the interface size is a setting, not a key.
        cc.egui_ctx.options_mut(|o| {
            o.input_options.line_scroll_speed = app::WHEEL_LINE_PX;
            o.zoom_with_keyboard = false;
        });
        Ok(Box::new(app))
    }))
}
