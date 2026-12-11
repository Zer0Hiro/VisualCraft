//! VisualCraft: a lightweight, modern diagram editor.
// Release builds on Windows open no console window beside the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod catalog;
mod guides;
mod interop;
mod keys;
mod layout;
mod mcp;
mod minimap;
mod model;
mod pdf;
mod pinch;
mod render;
mod sample;
mod shapes;
mod theme;
mod update;

use eframe::egui;
use std::path::PathBuf;

/// The app icon for the window, taskbar and Alt+Tab (X11 and Windows; Wayland takes it from the
/// desktop file). The same picture as packaging/visualcraft.svg.
fn window_icon() -> egui::IconData {
    let png = include_bytes!("../packaging/icons/visualcraft-256.png");
    match image::load_from_memory_with_format(png, image::ImageFormat::Png) {
        Ok(img) => {
            let img = img.into_rgba8();
            egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result<()> {
    // `visualcraft mcp`: serve AI agents over standard input and output, with no window.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        mcp::serve();
        return Ok(());
    }
    let mut screenshot = None;
    let mut open = None;
    let mut diagram: Option<String> = None;
    let mut dark: Option<bool> = None;
    let mut grid: Option<bool> = None;
    let mut look: Option<theme::Look> = None;
    let mut find: Option<String> = None;
    let mut shortcuts = false;
    let mut settings = false;
    let mut pdf_out: Option<PathBuf> = None;
    let mut all_diagrams = false;
    let mut page = pdf::PageSize::Fit;
    let mut zoom: Option<f32> = None;
    let mut text_pane: Option<String> = None;
    let mut select: Option<String> = None;
    let mut hover: Option<egui::Pos2> = None;
    // For pictures of the layout: the properties at the left, a bar hidden, the diagram list.
    let (mut props_side, mut hide_left, mut hide_right, mut list_diagrams) = (None, false, false, false);
    // The bars' sizes (list width, properties width, properties height at the bottom), a click
    // before the picture (to open a menu), and a window of the Help menu.
    let mut sizes: [Option<f32>; 3] = [None; 3];
    let mut click: Option<egui::Pos2> = None;
    let mut help: Option<String> = None;
    let point = |v: Option<String>| {
        let v = v?;
        let (x, y) = v.split_once(',')?;
        Some(egui::pos2(x.trim().parse().ok()?, y.trim().parse().ok()?))
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => screenshot = args.next().map(PathBuf::from),
            "--diagram" => diagram = args.next(),
            "--dark" => dark = Some(true),
            "--light" => dark = Some(false),
            "--grid" => grid = Some(true),
            "--no-grid" => grid = Some(false),
            "--theme" => match args.next().as_deref().and_then(theme::Look::named) {
                Some(l) => look = Some(l),
                None => eprintln!("--theme takes mono, soft or catppuccin."),
            },
            "--find" => find = args.next(),
            "--shortcuts" => shortcuts = true,
            "--settings" => settings = true,
            "--pdf" => pdf_out = args.next().map(PathBuf::from),
            "--all-diagrams" => all_diagrams = true,
            "--page" => {
                page = match args.next().as_deref().map(str::to_ascii_lowercase).as_deref() {
                    Some("a4") => pdf::PageSize::A4,
                    Some("letter") => pdf::PageSize::Letter,
                    _ => pdf::PageSize::Fit,
                }
            }
            "--zoom" => zoom = args.next().and_then(|z| z.parse().ok()),
            "--text-pane" => text_pane = args.next(),
            "--select" => select = args.next(),
            "--props-left" => props_side = Some(app::PropsSide::Left),
            "--props-bottom" => props_side = Some(app::PropsSide::Bottom),
            "--left-width" => sizes[0] = args.next().and_then(|v| v.parse().ok()),
            "--props-width" => sizes[1] = args.next().and_then(|v| v.parse().ok()),
            "--props-height" => sizes[2] = args.next().and_then(|v| v.parse().ok()),
            "--click" => click = point(args.next()),
            "--help-window" => help = args.next(),
            "--hide-left" => hide_left = true,
            "--hide-right" => hide_right = true,
            "--list-diagrams" => list_diagrams = true,
            "--hover" => hover = point(args.next()),
            "-h" | "--help" => {
                println!("visualcraft [project.vcraft] [--diagram NAME (* and ? allowed)] [--dark | --light] [--grid | --no-grid] [--theme mono|soft|catppuccin] [--find TEXT] [--shortcuts] [--settings] [--select SHAPE] [--zoom FACTOR] [--hover X,Y] [--click X,Y] [--props-left] [--props-bottom] [--left-width W] [--props-width W] [--props-height H] [--hide-left] [--hide-right] [--list-diagrams] [--help-window guide|formats|about] [--text-pane mermaid|plantuml] [--screenshot out.png] [--pdf out.pdf [--all-diagrams] [--page fit|a4|letter]]\n       visualcraft mcp   (an MCP server for AI agents, over standard input and output)");
                return Ok(());
            }
            _ => open = Some(PathBuf::from(a)),
        }
    }

    // Writing a PDF needs no window: export and leave.
    if let Some(path) = pdf_out {
        let mut app = app::App::new(None, open);
        if let Some(name) = &diagram {
            if !app.show_diagram(name) {
                eprintln!("Diagram \"{name}\" not found.");
            }
        }
        match app.pdf_bytes(all_diagrams, page).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())) {
            Ok(()) => println!("Wrote {}", path.display()),
            Err(e) => {
                eprintln!("Couldn't write the PDF: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("VisualCraft")
        // On Wayland the icon comes from visualcraft.desktop, found through this id.
        .with_app_id("visualcraft")
        .with_icon(window_icon())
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
        if let Some(dark) = dark {
            app.dark = dark;
        }
        if let Some(grid) = grid {
            app.show_grid = grid;
        }
        if let Some(look) = look {
            app.look = look;
        }
        if let Some(name) = &diagram {
            if !app.show_diagram(name) {
                eprintln!("Diagram \"{name}\" not found.");
            }
        }
        if let Some(name) = &select {
            if !app.select_named(name) {
                eprintln!("Shape \"{name}\" not found.");
            }
        }
        if let Some(side) = props_side {
            app.props_side = side;
        }
        for (size, given) in [&mut app.left_width, &mut app.props_width, &mut app.props_height].into_iter().zip(sizes) {
            *size = given.unwrap_or(*size);
        }
        app.click_at = click;
        if let Some(name) = &help {
            if !app.open_help(name) {
                eprintln!("--help-window takes guide, formats or about.");
            }
        }
        app.hide_left |= hide_left;
        app.hide_right |= hide_right;
        if list_diagrams {
            app.left_tab = app::LeftTab::Diagrams;
        }
        app.start_zoom = zoom;
        app.hover_at = hover;
        if let Some(text) = &find {
            app.open_find(text);
        }
        if settings {
            app.open_settings();
        }
        if shortcuts {
            app.open_shortcuts();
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
