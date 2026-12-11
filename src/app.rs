//! The editor window: diagram list and palette on the left, canvas in the middle,
//! properties on the right.

use crate::catalog::{Catalog, ElementSpec, Kind, Shape};
use crate::model::{self, Diagram, Edge, Node, Project, FILE_EXTENSION};
use crate::interop;
use crate::keys::{self, Action, Keymap};
use crate::layout;
use crate::pdf;
use crate::render::{self, Palette, View};
use crate::shapes;
use crate::theme::{self, accent, canvas_fill, family_colour, hairline, icon_ink, ink, muted, panel_fill, row_fill};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Key,
    Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[path = "chrome.rs"]
mod chrome;

#[path = "textpane.rs"]
mod textpane;

#[path = "help.rs"]
mod help;

pub const GRID: f32 = 10.0;
pub const UNDO_LIMIT: usize = 30;
pub const RECENT_LIMIT: usize = 10;
/// Each paste lands this much further along than the last.
pub const PASTE_STEP: f32 = 10.0;
const ZOOM_MIN: f32 = 0.1;
const ZOOM_MAX: f32 = 100.0;
/// Zoom In / Zoom Out add or subtract this.
const ZOOM_STEP: f32 = 0.1;

/// A zoom rounded to a whole percent, as the reference rounds each zoom it sets
/// (round(zoom * 100) / 100), so stepping after a pinch lands on clean values again.
fn whole_percent(zoom: f32) -> f32 {
    (zoom * 100.0).round() / 100.0
}
/// Pixels a mouse-wheel notch scrolls: the reference app scrolls getScrollAmount() * rotation * 10
///, with Java's usual
/// scroll amount of 3.
pub const WHEEL_LINE_PX: f32 = 30.0;
/// How long a message stays on the canvas before it fades away.
const TOAST_SECS: f32 = 6.0;
/// The view glides this long to a search result, a linked shape, the fitted diagram or a place
/// clicked in the minimap; a little longer for a long way.
const GLIDE_SECS: f32 = 0.22;
const GLIDE_LONG_SECS: f32 = 0.28;
/// Zoom In / Zoom Out ease to the next step over this long.
const ZOOM_SECS: f32 = 0.12;
/// The rings around a shape just arrived at last this long.
const PULSE_SECS: f32 = 0.6;
/// The search, dialogs and messages fade in over this long, linearly (alpha = elapsed / duration),
/// the same curve as the original's only fade (`v.pg.af`, 500 ms there, out of white).
const FADE_SECS: f32 = 0.14;
/// Buttons, rows and tiles fade to their hover fill over this long.
const HOVER_SECS: f32 = 0.12;

/// The view on its way to another place in a diagram.
struct Glide {
    diagram: u64,
    from: (Vec2, f32),
    to: (Vec2, f32),
    /// Filled in by the first frame that moves it.
    start: Option<f64>,
    secs: f32,
    /// Start at full speed and settle (a zoom step) rather than ease in and out (a jump).
    ease_out: bool,
}

#[derive(Clone, PartialEq)]
enum Tool {
    Select,
    Place(String),
    Connect(String),
}

enum Drag {
    None,
    Pan,
    Move { start: Pos2, orig: Vec<(u64, [f32; 4])> },
    Resize { id: u64, handle: usize, orig: Rect },
    Marquee { start: Pos2 },
    Connect { from: u64, elem: String },
    Label { edge: u64, slot: usize, start: Pos2, orig: [f32; 2] },
    /// Moving a connector's start (0) or end (1) to another spot or shape.
    End { edge: u64, end: usize },
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    None,
    Node(u64),
    Edge(u64),
    /// A connector's text: the connector and which text (0 name, 1 start end, 2 far end).
    Label(u64, usize),
    /// The start (0) or end (1) dot of a selected connector.
    End(u64, usize),
    Handle(u64, usize),
    Connector(u64),
}

struct NewDiagram {
    family: String,
    query: String,
    name: String,
    chosen: Option<String>,
}

enum Capture {
    /// `--screenshot`: save the whole window, then quit.
    Window(PathBuf),
    /// Export the canvas to a PNG.
    Canvas(PathBuf),
}

enum Pending {
    None,
    New,
    Open(Option<PathBuf>),
    Quit,
}

/// What to do with the file the person picks in a file window.
enum Picked {
    Open,
    /// Save the project there, then carry on with the action that asked for it.
    Save(Pending),
    /// Write this text (SVG drawing or another diagram format) there.
    Write(String),
    /// Write the whole project there as a VPP project.
    Vpp,
    Png,
    /// Write these bytes (a PDF) there.
    Bytes(Vec<u8>),
    /// Open this source file or folder as a class diagram.
    Code,
    /// Write the current class diagram as starter code into this folder.
    WriteCode(interop::code::Lang),
}

/// A file window running on its own thread, so the app keeps drawing while it is open.
struct FileWindow {
    purpose: Picked,
    answer: std::sync::mpsc::Receiver<Option<PathBuf>>,
}

pub struct App {
    cat: Catalog,
    project: Project,
    saved: Project,
    path: Option<PathBuf>,
    current: usize,
    views: HashMap<u64, (Vec2, f32)>,
    sel: Vec<u64>,
    tool: Tool,
    drag: Drag,
    undo: Vec<Project>,
    redo: Vec<Project>,
    palette_query: String,
    new_diagram: Option<NewDiagram>,
    rename_diagram: Option<(usize, String)>,
    pub dark: bool,
    /// Settings > Appearance > Style: which palette the interface wears.
    pub look: theme::Look,
    show_props: bool,
    /// The diagrams sidebar on the left and the properties panel on the right can be hidden.
    pub hide_left: bool,
    pub hide_right: bool,
    show_grid: bool,
    snap: bool,
    status: String,
    /// The message the toast is showing, and when it appeared (to hide it after a while).
    toast: String,
    toast_at: f64,
    editing: Option<(u64, String)>,
    clipboard: (Vec<Node>, Vec<Edge>),
    recent: Vec<PathBuf>,
    last_connector: HashMap<String, String>,
    canvas_rect: Rect,
    /// The diagram whose view was fitted automatically, and the canvas size it was fitted to.
    /// It re-fits when the window changes size, until the person zooms or pans.
    auto_fit: Option<(u64, Vec2)>,
    context_hit: Hit,
    confirm: Pending,
    /// A paste or duplicate of many shapes waiting to be acknowledged ("Paste" or "Duplicate", how
    /// many), and whether the person asked not to be told again this session.
    big_paste: Option<(&'static str, usize)>,
    /// The PDF export window, while it is open.
    pdf_export: Option<PdfExport>,
    big_paste_quiet: bool,
    /// Diagrams (by id) that links were followed from, for Back (Alt ←).
    back: Vec<u64>,
    /// The search over the whole project (Ctrl F), while it is open.
    find: Option<Find>,
    /// The text editor pane (Ctrl T).
    text: textpane::TextPane,
    frames: u64,
    /// The title last sent to the window, so it is sent again only when it changes.
    window_title: String,
    screenshot_path: Option<PathBuf>,
    capture: Option<(Capture, u32)>,
    captured: Arc<Mutex<Option<Arc<ColorImage>>>>,
    hide_selection: bool,
    /// A shape just jumped to (from a search result or a link) and when its highlight began;
    /// the time is filled in by the first frame that draws it.
    pulse: Option<(u64, Option<f64>)>,
    /// Where the view is gliding to, while it is.
    glide: Option<Glide>,
    /// When each thing that fades in (the search, a dialog) appeared, and the last frame it was
    /// drawn in.
    fades: HashMap<&'static str, (f64, u64)>,
    /// Settings > Appearance: nothing glides, pulses or fades.
    reduce_motion: bool,
    /// The side of the board the properties bar stands at.
    pub props_side: PropsSide,
    /// How wide the list panel and the properties bar are, and how tall the properties bar is
    /// at the bottom of the board. Dragging a bar's inner edge changes them.
    pub left_width: f32,
    pub props_width: f32,
    pub props_height: f32,
    /// How far the pointer was from a bar's edge when it took hold of it.
    edge_grab: f32,
    /// What the list panel beside the rail lists.
    pub left_tab: LeftTab,
    /// How far the properties bar has been dragged from its place, while it is.
    props_drag: Option<Vec2>,
    /// The side the dragged properties bar would snap to if let go now.
    props_target: PropsSide,
    /// Where the properties bar's top left corner is this frame.
    props_at: Pos2,
    /// The properties bar gliding to its side: where its corner was let go, and when.
    props_slide: Option<(Pos2, f64)>,
    /// Which groups of the shape list are folded: shapes, connectors, other diagram types.
    fold: [bool; 3],
    /// What is typed in the search over the list of diagrams.
    diagram_query: String,
    /// The selection as of last frame: a new one opens the properties.
    last_sel: Vec<u64>,
    /// Shapes being moved or resized catch on the edges, centres and gaps of those around them.
    align_guides: bool,
    /// What lines up right now, drawn while dragging.
    guides: crate::guides::Marks,
    show_minimap: bool,
    minimap: crate::minimap::Minimap,
    /// `--zoom`: the zoom a screenshot is taken at, instead of fitting the diagram.
    pub start_zoom: Option<f32>,
    /// Where the pointer rests in a picture of the interface (`--hover X,Y`).
    pub hover_at: Option<Pos2>,
    /// Where the pointer clicks once before a picture of the interface (`--click X,Y`).
    pub click_at: Option<Pos2>,
    /// The mode and motion the style was last built for.
    style_applied: Option<(bool, bool, theme::Look)>,
    file_window: Option<FileWindow>,
    /// Set when the window should close at the next frame (after a save on quit).
    close_now: bool,
    /// Two-finger scrolling zooms instead of panning (touchpads without pinch support).
    scroll_zooms: bool,
    /// Touchpad pinches the window system doesn't pass on (Linux Wayland).
    pub pinch: Option<crate::pinch::Pinch>,
    /// Name typed for a new shape detail in the properties panel.
    new_detail: String,
    /// The Settings window is open.
    settings_open: bool,
    /// The keyboard shortcuts window, and the command waiting there for new keys.
    shortcuts_open: bool,
    capturing: Option<Action>,
    /// The person's shortcuts on top of the defaults.
    keys: Keymap,
    /// The settings as last saved, to notice changes.
    prefs: Prefs,
    /// Follow the system's light or dark theme.
    system_theme: bool,
    /// Interface size (egui zoom factor).
    ui_scale: f32,
    /// Grid spacing in diagram units.
    grid: f32,
    /// Connector style new diagrams start with.
    new_connectors: model::ConnectorStyle,
    /// Open the last project again at start.
    reopen_last: bool,
    /// Longest wait in minutes between the first unsaved change and an autosave (0 is off).
    autosave_minutes: u32,
    /// The project as autosave last saw it, when it last changed, and when the first unsaved
    /// change since a save came (see `autosave`).
    autosave_seen: Option<Project>,
    last_change: f64,
    first_change: Option<f64>,
    /// Look for a newer release at start.
    check_updates: bool,
    update: Option<crate::update::Updater>,
    /// The person asked for the update check (Help), so its outcome is told even when there is
    /// nothing new.
    update_asked: bool,
    /// The windows of the Help menu.
    help_open: Option<help::Topic>,
    /// Start the program again once the window has closed (to run an installed update).
    restart: bool,
}

impl App {
    pub fn new(screenshot_path: Option<PathBuf>, open: Option<PathBuf>) -> Self {
        let cat = Catalog::load();
        let project = crate::sample::sample_project(&cat);
        let status = "Welcome! Pick a diagram on the left, or create one with +.".to_string();
        let mut app = App {
            cat,
            saved: project.clone(),
            project,
            path: None,
            current: 0,
            views: HashMap::new(),
            sel: vec![],
            tool: Tool::Select,
            drag: Drag::None,
            undo: vec![],
            redo: vec![],
            palette_query: String::new(),
            new_diagram: None,
            rename_diagram: None,
            dark: false,
            look: theme::Look::default(),
            show_props: false,
            hide_left: false,
            hide_right: false,
            show_grid: false,
            snap: false,
            status,
            toast: String::new(),
            toast_at: 0.0,
            editing: None,
            clipboard: (vec![], vec![]),
            recent: load_recent(),
            last_connector: HashMap::new(),
            canvas_rect: Rect::NOTHING,
            auto_fit: None,
            context_hit: Hit::None,
            confirm: Pending::None,
            big_paste: None,
            pdf_export: None,
            big_paste_quiet: false,
            back: vec![],
            find: None,
            text: textpane::TextPane::new(),
            frames: 0,
            window_title: String::new(),
            screenshot_path,
            capture: None,
            captured: Arc::new(Mutex::new(None)),
            hide_selection: false,
            pulse: None,
            glide: None,
            fades: HashMap::new(),
            reduce_motion: false,
            props_side: PropsSide::default(),
            left_width: chrome::PANEL,
            props_width: chrome::PROPS,
            props_height: chrome::PROPS_HEIGHT,
            edge_grab: 0.0,
            left_tab: LeftTab::Shapes,
            props_drag: None,
            props_target: PropsSide::default(),
            props_at: Pos2::ZERO,
            props_slide: None,
            fold: [false; 3],
            diagram_query: String::new(),
            last_sel: vec![],
            align_guides: true,
            guides: Default::default(),
            show_minimap: true,
            minimap: Default::default(),
            start_zoom: None,
            hover_at: None,
            style_applied: None,
            file_window: None,
            close_now: false,
            scroll_zooms: false,
            pinch: None,
            new_detail: String::new(),
            settings_open: false,
            shortcuts_open: false,
            update_asked: false,
            help_open: None,
            click_at: None,
            capturing: None,
            keys: Keymap::default(),
            prefs: Prefs::default(),
            system_theme: false,
            ui_scale: 1.0,
            grid: GRID,
            new_connectors: model::ConnectorStyle::default(),
            reopen_last: false,
            autosave_minutes: 0,
            autosave_seen: None,
            last_change: 0.0,
            first_change: None,
            check_updates: true,
            update: None,
            restart: false,
        };
        // Your settings from last time; pictures for checks and tests use the defaults.
        let own_settings = !cfg!(test) && app.screenshot_path.is_none();
        if own_settings {
            app.set_prefs(load_prefs());
        }
        app.prefs = app.current_prefs();
        let open = open.or_else(|| {
            let last = app.recent.first().filter(|p| p.exists()).cloned();
            last.filter(|_| own_settings && app.reopen_last)
        });
        if let Some(p) = open {
            app.run_pending(Pending::Open(Some(p)));
        }
        app
    }

    /// Looks for a newer release in the background, unless turned off in Settings. Pictures for
    /// checks and tests never look.
    pub fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.check_updates && !cfg!(test) && self.screenshot_path.is_none() {
            self.update = Some(crate::update::Updater::start(ctx));
        }
    }

    // ----- settings ------------------------------------------------------

    fn current_prefs(&self) -> Prefs {
        Prefs {
            dark: self.dark,
            look: self.look,
            system_theme: self.system_theme,
            ui_scale: self.ui_scale,
            show_grid: self.show_grid,
            snap: self.snap,
            grid: self.grid,
            show_props: self.show_props,
            hide_left: self.hide_left,
            hide_right: self.hide_right,
            props_side: self.props_side,
            props_left: false,
            left_width: self.left_width,
            props_width: self.props_width,
            props_height: self.props_height,
            scroll_zooms: self.scroll_zooms,
            new_connectors: self.new_connectors,
            reopen_last: self.reopen_last,
            autosave_minutes: self.autosave_minutes,
            check_updates: self.check_updates,
            align_guides: self.align_guides,
            minimap: self.show_minimap,
            reduce_motion: self.reduce_motion,
            text_pane: self.text.open,
            text_pane_width: self.text.width,
            text_lang: self.text.lang,
            shortcuts: self.keys,
            layout: LAYOUT_VERSION,
        }
    }

    fn set_prefs(&mut self, p: Prefs) {
        (self.dark, self.system_theme, self.ui_scale, self.show_grid, self.snap, self.grid) = (p.dark, p.system_theme, p.ui_scale, p.show_grid, p.snap, p.grid);
        (self.show_props, self.scroll_zooms, self.new_connectors, self.reopen_last, self.autosave_minutes) = (p.show_props, p.scroll_zooms, p.new_connectors, p.reopen_last, p.autosave_minutes);
        (self.hide_left, self.hide_right, self.props_side, self.check_updates) = (p.hide_left, p.hide_right, p.side(), p.check_updates);
        // Sizes from an edited file are brought back within what the bars allow.
        (self.left_width, self.props_width, self.props_height) = chrome::bar_sizes(p.left_width, p.props_width, p.props_height);
        (self.align_guides, self.show_minimap, self.reduce_motion) = (p.align_guides, p.minimap, p.reduce_motion);
        (self.text.open, self.text.lang) = (p.text_pane, p.text_lang);
        self.text.set_width(p.text_pane_width);
        self.keys = p.shortcuts;
        self.look = p.look;
        // A size or grid from a newer or edited file falls back to a sensible one.
        if !(0.5..=3.0).contains(&self.ui_scale) {
            self.ui_scale = 1.0;
        }
        if !(1.0..=200.0).contains(&self.grid) {
            self.grid = GRID;
        }
    }

    /// The Settings window. Changes apply at once and are remembered for next time.
    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let shown = egui::Window::new("Settings").open(&mut open).fade_in(false).fade_out(false).collapsible(false).resizable(false).default_width(340.0).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            // A label on the left, its control on the right.
            let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| add(ui));
                });
            };
            section(ui, "Appearance");
            row(ui, "Theme", &mut |ui| {
                for (system, dark, label) in [(true, false, "System"), (false, true, "Dark"), (false, false, "Light")] {
                    let on = self.system_theme == system && (system || self.dark == dark);
                    if ui.add(egui::Button::selectable(on, label)).clicked() {
                        self.system_theme = system;
                        if !system {
                            self.dark = dark;
                        }
                    }
                }
            });
            row(ui, "Style", &mut |ui| {
                for look in theme::Look::ALL.into_iter().rev() {
                    if ui.add(egui::Button::selectable(self.look == look, look.label())).clicked() {
                        self.look = look;
                    }
                }
            });
            row(ui, "Interface size", &mut |ui| {
                let label = |s: f32| format!("{}%", (s * 100.0).round() as i32);
                egui::ComboBox::from_id_salt("ui-scale").selected_text(label(self.ui_scale)).width(90.0).icon(chevron).show_ui(ui, |ui| {
                    for s in UI_SCALES {
                        ui.selectable_value(&mut self.ui_scale, s, label(s));
                    }
                });
            });
            check(ui, &mut self.reduce_motion, "Reduce motion").on_hover_text("The view jumps instead of gliding, and nothing pulses or fades.");
            ui.add_space(8.0);
            section(ui, "Canvas");
            check(ui, &mut self.show_grid, "Show grid");
            check(ui, &mut self.snap, "Snap to grid");
            check(ui, &mut self.align_guides, "Alignment guides").on_hover_text("Shapes you move or resize catch on the edges, centres and equal gaps of the shapes around them. Hold Alt to move freely.");
            check(ui, &mut self.show_minimap, "Minimap").on_hover_text(MINIMAP_TIP);
            row(ui, "Grid size", &mut |ui| {
                egui::ComboBox::from_id_salt("grid-size").selected_text(format!("{}", self.grid)).width(90.0).icon(chevron).show_ui(ui, |ui| {
                    for g in GRID_SIZES {
                        ui.selectable_value(&mut self.grid, g, format!("{g}"));
                    }
                });
            });
            row(ui, "New diagrams' connectors", &mut |ui| {
                egui::ComboBox::from_id_salt("new-connectors").selected_text(self.new_connectors.label()).width(150.0).icon(chevron).show_ui(ui, |ui| {
                    for c in model::ConnectorStyle::ALL {
                        ui.selectable_value(&mut self.new_connectors, c, c.label());
                    }
                });
            });
            toggle_shown(ui, &mut self.hide_left, "Show the sidebar", &self.keys.text(Action::Sidebar));
            toggle_shown(ui, &mut self.hide_right, "Show the properties panel", &self.keys.text(Action::Properties));
            check(ui, &mut self.show_props, "Always show the properties panel");
            ui.add_space(8.0);
            section(ui, "Files");
            check(ui, &mut self.reopen_last, "Open the last project at start");
            row(ui, "Autosave", &mut |ui| {
                let label = |m: u32| if m == 0 { "Off".to_string() } else { format!("Within {m} min") };
                egui::ComboBox::from_id_salt("autosave").selected_text(label(self.autosave_minutes)).width(120.0).icon(chevron).show_ui(ui, |ui| {
                    for m in AUTOSAVE_MINUTES {
                        ui.selectable_value(&mut self.autosave_minutes, m, label(m));
                    }
                });
            });
            ui.label(RichText::new("Autosave writes VisualCraft projects that already have a file; .vpp files are only written when you save.").size(12.0).weak());
            ui.add_space(8.0);
            section(ui, "Touchpad and mouse");
            check(ui, &mut self.scroll_zooms, "Scroll zooms (touchpad)").on_hover_text("Two-finger scrolling up and down zooms; Shift + scroll pans. Ctrl + scroll always zooms.");
            ui.add_space(8.0);
            section(ui, "Updates");
            check(ui, &mut self.check_updates, "Check for updates at start").on_hover_text("Asks GitHub for the newest release when VisualCraft starts.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Reset to defaults").clicked() {
                    // Shortcuts have their own reset in their window.
                    let keys = self.keys;
                    self.set_prefs(Prefs::default());
                    self.keys = keys;
                }
                if ui.button("Keyboard shortcuts…").on_hover_text(self.keys.text(Action::Shortcuts)).clicked() {
                    self.shortcuts_open = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(env!("CARGO_PKG_VERSION")).size(12.0).weak()).on_hover_text("VisualCraft version");
                });
            });
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "settings", shown.response.layer_id);
        }
        self.settings_open = open;
        let now = self.current_prefs();
        if now != self.prefs {
            if !cfg!(test) && self.screenshot_path.is_none() {
                save_prefs(&now);
            }
            self.prefs = now;
        }
    }

    /// Opens the keyboard shortcuts window (for `--shortcuts` pictures).
    pub fn open_settings(&mut self) {
        self.settings_open = true;
    }

    pub fn open_shortcuts(&mut self) {
        self.shortcuts_open = true;
    }

    /// Every shortcut, and a way to give a command other keys: click its keys, press the new
    /// ones. Changes are saved with the other settings.
    fn shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_open {
            self.capturing = None;
            return;
        }
        let mut open = true;
        let mut note: Option<String> = None;
        // A command waiting for keys takes the next key press, before anything else sees it.
        if let Some(action) = self.capturing {
            let press = ctx.input_mut(|i| {
                let found = i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*modifiers, *key)),
                    _ => None,
                });
                if found.is_some() {
                    i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
                }
                found
            });
            match press {
                Some((m, Key::Escape)) if m.is_none() => self.capturing = None,
                Some((m, k)) if keys::usable(m, k) => {
                    let took = self.keys.bind(action, m, k);
                    if !took.is_empty() {
                        let names: Vec<&str> = took.iter().map(|a| a.label()).collect();
                        note = Some(format!("{} was taken from {}.", keys::shortcut_text(m, k), names.join(", ")));
                    }
                    self.capturing = None;
                }
                Some(_) => note = Some("Hold Ctrl or Alt with the key (function keys work alone).".into()),
                None => {}
            }
        }
        let capturing = self.capturing;
        let dark = self.dark;
        let mut pick: Option<Action> = None;
        let mut reset: Option<Action> = None;
        let mut clear: Option<Action> = None;
        let mut reset_all = false;
        let shown = egui::Window::new("Keyboard shortcuts").open(&mut open).fade_in(false).fade_out(false).collapsible(false).resizable(false).default_width(440.0).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label(RichText::new("Click a shortcut, then press the new keys. Esc cancels.").size(12.5).color(muted(dark)));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.7).show(ui, |ui| {
                for (group, actions) in keys::GROUPS {
                    section(ui, group);
                    for &action in actions {
                        ui.horizontal(|ui| {
                            ui.label(action.label());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let changed = !self.keys.is_default(action);
                                if changed && icon_button(ui, Icon::Undo, true, "Back to the default keys", None).clicked() {
                                    reset = Some(action);
                                }
                                let waiting = capturing == Some(action);
                                let text = if waiting {
                                    "Press keys…".to_string()
                                } else {
                                    let t = self.keys.all_text(action);
                                    if t.is_empty() { "None".into() } else { t }
                                };
                                let (fill, words) = if waiting { theme::primary() } else { theme::chip(dark) };
                                let chip = ui.add(egui::Button::new(RichText::new(text).size(13.0).color(words)).fill(fill).stroke(Stroke::NONE).corner_radius(7)).on_hover_text("Click, then press the new keys. Right-click for no keys.");
                                if chip.clicked() {
                                    pick = Some(action);
                                }
                                if chip.secondary_clicked() {
                                    clear = Some(action);
                                }
                            });
                        });
                    }
                    ui.add_space(8.0);
                }
                section(ui, "Fixed");
                for (label, keys) in keys::FIXED {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(keys).size(13.0).color(muted(dark)));
                        });
                    });
                }
            });
            if let Some(n) = &note {
                ui.add_space(6.0);
                ui.label(RichText::new(n).size(12.5).color(accent()));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Reset all").clicked() {
                    reset_all = true;
                }
            });
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "shortcuts", shown.response.layer_id);
        }
        if let Some(a) = pick {
            self.capturing = if capturing == Some(a) { None } else { Some(a) };
        }
        if let Some(a) = reset {
            self.keys.reset(a);
        }
        if let Some(a) = clear {
            self.keys.clear(a);
            self.capturing = None;
        }
        if reset_all {
            self.keys = Keymap::default();
            self.capturing = None;
        }
        if let Some(n) = note {
            self.status = n;
        }
        self.shortcuts_open = open;
        if !open {
            self.capturing = None;
        }
    }

    // ----- small helpers -------------------------------------------------

    fn diagram(&self) -> Option<&Diagram> {
        self.project.diagrams.get(self.current)
    }
    fn diagram_mut(&mut self) -> Option<&mut Diagram> {
        self.project.diagrams.get_mut(self.current)
    }
    fn dirty(&self) -> bool {
        self.project != self.saved
    }
    fn palette(&self) -> Palette {
        if self.dark {
            Palette::dark()
        } else {
            Palette::light()
        }
    }
    fn view_state(&self) -> (Vec2, f32) {
        self.diagram()
            .and_then(|d| self.views.get(&d.id).copied())
            .unwrap_or((vec2(40.0, 40.0), 1.0))
    }
    fn set_view_state(&mut self, pan: Vec2, zoom: f32) {
        self.auto_fit = None;
        self.glide = None;
        if let Some(id) = self.diagram().map(|d| d.id) {
            self.views.insert(id, (pan, zoom.clamp(ZOOM_MIN, ZOOM_MAX)));
        }
    }
    /// Pick the first diagram whose whole name matches `pattern`, as the reference command line
    /// does: any case, `*` for any run of characters, `?` for one.
    pub fn show_diagram(&mut self, pattern: &str) -> bool {
        match self.project.diagrams.iter().position(|d| name_matches(pattern, &d.name)) {
            Some(i) => {
                self.current = i;
                self.sel.clear();
                true
            }
            None => false,
        }
    }

    fn view(&self) -> View {
        let (pan, zoom) = self.view_state();
        View { origin: self.canvas_rect.min, pan, zoom }
    }

    /// Remember the project before a change so it can be undone.
    fn checkpoint(&mut self) {
        self.undo.push(self.project.clone());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    fn do_undo(&mut self) {
        if let Some(p) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, p));
            self.after_history();
            self.status = "Undone".into();
        }
    }
    fn do_redo(&mut self) {
        if let Some(p) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, p));
            self.after_history();
            self.status = "Redone".into();
        }
    }
    fn after_history(&mut self) {
        self.current = self.current.min(self.project.diagrams.len().saturating_sub(1));
        self.sel.clear();
        self.editing = None;
    }

    fn snap_v(&self, v: f32) -> f32 {
        if self.snap {
            model::snap(v, self.grid)
        } else {
            v
        }
    }

    fn default_connector(&self) -> Option<String> {
        let d = self.diagram()?;
        if let Some(c) = self.last_connector.get(&d.kind) {
            return Some(c.clone());
        }
        let dt = self.cat.diagram(&d.kind)?;
        let edges: Vec<&String> = dt.elements.iter().filter(|e| self.cat.spec(e).is_edge()).collect();
        let preferred = [
            "Association", "ControlFlow", "BPSequenceFlow", "Transition2", "FlowchartFlowline",
            "Message", "DFDataFlow", "C4modelRelationship", "MindConnector", "EPCControlFlow",
        ];
        preferred
            .iter()
            .find(|p| edges.iter().any(|e| e.as_str() == **p))
            .map(|s| s.to_string())
            .or_else(|| edges.first().map(|s| s.to_string()))
            .or_else(|| Some("Association".into()))
    }

    // ----- file actions --------------------------------------------------

    fn request(&mut self, action: Pending) {
        if self.dirty() {
            self.confirm = action;
        } else {
            self.run_pending(action);
        }
    }

    fn run_pending(&mut self, action: Pending) {
        match action {
            Pending::None | Pending::Quit => {}
            Pending::New => {
                let mut p = Project { name: "Untitled project".into(), diagrams: vec![], next_id: 0 };
                let id = p.new_id();
                p.diagrams.push(Diagram { connectors: self.new_connectors, ..Diagram::new(id, "Class Diagram 1".into(), "Class Diagram".into()) });
                self.replace_project(p, None);
                self.status = "New project".into();
            }
            Pending::Open(None) => {
                self.ask_file(Picked::Open, || {
                    let mut dialog = rfd::FileDialog::new().add_filter("Diagrams", &interop::Format::all_open_extensions());
                    for f in [interop::Format::VisualCraft, interop::Format::Vpp, interop::Format::Mermaid, interop::Format::PlantUml, interop::Format::DrawIo, interop::Format::Xmi, interop::Format::Dot, interop::Format::Sql] {
                        dialog = dialog.add_filter(f.label(), f.extensions());
                    }
                    dialog.add_filter("All files", &["*"]).pick_file()
                });
            }
            Pending::Open(Some(path)) => self.open_path(path),
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        match interop::import(&path, &self.cat) {
            Ok(p) => {
                // Other formats open as a new, unsaved project so the original file is never overwritten.
                let native = path.extension().is_some_and(|e| e == FILE_EXTENSION);
                let shapes: usize = p.diagrams.iter().map(|d| d.nodes.len()).sum();
                let diagrams = p.diagrams.len();
                self.replace_project(p, native.then(|| path.clone()));
                if native {
                    self.push_recent(path.clone());
                    self.status = format!("Opened {}", path.display());
                } else {
                    // Nothing is saved as a VisualCraft project yet, so closing asks first.
                    self.saved = Project { name: String::new(), diagrams: vec![], next_id: 0 };
                    self.status = format!("Imported {diagrams} diagram(s) with {shapes} shapes from {} — Save to keep it as a VisualCraft project", path.display());
                }
            }
            Err(e) => self.status = format!("Couldn't open {}: {e}", path.display()),
        }
    }

    /// Show a file window on its own thread; the answer is handled in `poll_file_window`.
    fn ask_file(&mut self, purpose: Picked, show: impl FnOnce() -> Option<PathBuf> + Send + 'static) {
        if self.file_window.is_some() {
            self.status = "A file window is already open".into();
            return;
        }
        let (tx, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(show());
        });
        self.file_window = Some(FileWindow { purpose, answer });
    }

    fn poll_file_window(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.file_window else { return };
        let path = match w.answer.try_recv() {
            Ok(p) => p,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        let Some(w) = self.file_window.take() else { return };
        let Some(path) = path else { return };
        match w.purpose {
            Picked::Open => self.open_path(path),
            Picked::Save(then) => {
                let path = if path.extension().is_none() { path.with_extension(FILE_EXTENSION) } else { path };
                if self.write_project(path) {
                    self.after_save(then);
                }
            }
            Picked::Write(text) => {
                self.status = match std::fs::write(&path, text) {
                    Ok(()) => format!("Exported {}", path.display()),
                    Err(e) => format!("Couldn't export: {e}"),
                }
            }
            Picked::Vpp => {
                let path = if path.extension().is_none() { path.with_extension("vpp") } else { path };
                self.status = match interop::vpp_write::write(&self.project, &self.cat, &path) {
                    Ok(()) => format!("Exported {}", path.display()),
                    Err(e) => format!("Couldn't export: {e}"),
                }
            }
            Picked::Bytes(bytes) => {
                self.status = match std::fs::write(&path, bytes) {
                    Ok(()) => format!("Exported {}", path.display()),
                    Err(e) => format!("Couldn't export: {e}"),
                }
            }
            Picked::Code => self.request(Pending::Open(Some(path))),
            Picked::WriteCode(lang) => self.write_code(lang, &path),
            Picked::Png => {
                self.fit_view();
                self.hide_selection = true;
                self.capture = Some((Capture::Canvas(path), 3));
            }
        }
    }

    fn replace_project(&mut self, p: Project, path: Option<PathBuf>) {
        self.saved = p.clone();
        self.project = p;
        self.path = path;
        self.current = 0;
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        self.views.clear();
        self.editing = None;
    }

    /// Save, asking where when there's no file yet (or for Save as), then carry on with `then`.
    fn save(&mut self, save_as: bool, then: Pending) {
        match (&self.path, save_as) {
            (Some(p), false) => {
                if self.write_project(p.clone()) {
                    self.after_save(then);
                }
            }
            _ => {
                let name = format!("{}.{FILE_EXTENSION}", sanitize(&self.project.name));
                self.ask_file(Picked::Save(then), move || {
                    rfd::FileDialog::new().add_filter("VisualCraft project", &[FILE_EXTENSION]).add_filter("VPP project", &["vpp"]).set_file_name(name).save_file()
                });
            }
        }
    }

    /// Save to `path`: a .vpp is written as a VPP project, anything else as ours.
    fn write_project(&mut self, path: PathBuf) -> bool {
        let vpp = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpp"));
        let written = if vpp { interop::vpp_write::write(&self.project, &self.cat, &path) } else { self.project.save(&path) };
        match written {
            Ok(()) => {
                self.saved = self.project.clone();
                self.status = format!("Saved {}", path.display());
                self.push_recent(path.clone());
                self.path = Some(path);
                true
            }
            Err(e) => {
                self.status = format!("Couldn't save: {e}");
                false
            }
        }
    }

    /// Write a VisualCraft project that already has a file once it has unsaved changes, 
    /// AUTOSAVE_IDLE_SECS after the last change, or at
    /// the latest `autosave_minutes` after the first unsaved one, whichever comes first.
    /// A .vpp is left alone: writing one replaces the whole file.
    fn autosave(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.autosave_minutes == 0 || !self.dirty() {
            self.first_change = None;
            return;
        }
        if self.autosave_seen.as_ref() != Some(&self.project) {
            self.autosave_seen = Some(self.project.clone());
            self.last_change = now;
            self.first_change.get_or_insert(now);
        }
        let first = self.first_change.unwrap_or(now);
        let due = (self.last_change + AUTOSAVE_IDLE_SECS).min(first + self.autosave_minutes as f64 * 60.0);
        let ours = self.path.as_ref().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(FILE_EXTENSION))).cloned();
        let Some(path) = ours else { return };
        if now >= due {
            self.first_change = None;
            if self.write_project(path) {
                self.status = "Autosaved".into();
            }
        } else {
            // Wake up to save even when nothing else is happening.
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
        }
    }

    fn after_save(&mut self, then: Pending) {
        if matches!(then, Pending::Quit) {
            self.close_now = true;
        } else {
            self.run_pending(then);
        }
    }

    fn push_recent(&mut self, p: PathBuf) {
        self.recent.retain(|r| r != &p);
        self.recent.insert(0, p);
        self.recent.truncate(RECENT_LIMIT);
        save_recent(&self.recent);
    }

    fn export_svg(&mut self) {
        let Some(d) = self.diagram() else { return };
        let Some(bounds) = export_bounds(d) else {
            self.status = "Nothing to export yet".into();
            return;
        };
        let items = render::diagram_items(d, &self.cat, &Palette::light());
        let svg = render::to_svg(&items, bounds, Color32::WHITE);
        let name = sanitize(&d.name);
        self.ask_file(Picked::Write(svg), move || rfd::FileDialog::new().add_filter("SVG image", &["svg"]).set_file_name(format!("{name}.svg")).save_file());
    }

    /// Write the current diagram (or, for draw.io and XMI, every diagram) in another format.
    fn export_as(&mut self, format: interop::Format) {
        let Some(d) = self.diagram() else { return };
        if d.nodes.is_empty() {
            self.status = "Nothing to export yet".into();
            return;
        }
        let all = matches!(format, interop::Format::DrawIo | interop::Format::Xmi);
        let list: Vec<&Diagram> = if all { self.project.diagrams.iter().collect() } else { vec![d] };
        let name = sanitize(if all { &self.project.name } else { &d.name });
        let ext = format.extensions()[0];
        let text = match interop::export(&list, format, &self.cat) {
            Ok(t) => t,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let (label, exts) = (format.label(), format.extensions());
        self.ask_file(Picked::Write(text), move || rfd::FileDialog::new().add_filter(label, exts).set_file_name(format!("{name}.{ext}")).save_file());
    }

    /// Write the current class diagram as Java, Python or TypeScript files into `dir`.
    fn write_code(&mut self, lang: interop::code::Lang, dir: &std::path::Path) {
        let Some(d) = self.diagram() else { return };
        self.status = match interop::code::export(d, &self.cat, lang).and_then(|files| interop::code::write_files(dir, &files)) {
            Ok(n) => format!("Wrote {n} {} file(s) to {}", lang.label(), dir.display()),
            Err(e) => format!("Couldn't export code: {e}"),
        };
    }

    fn export_png(&mut self) {
        let Some(d) = self.diagram() else { return };
        if d.nodes.is_empty() {
            self.status = "Nothing to export yet".into();
            return;
        }
        let name = sanitize(&d.name);
        self.ask_file(Picked::Png, move || rfd::FileDialog::new().add_filter("PNG image", &["png"]).set_file_name(format!("{name}.png")).save_file());
    }

    // ----- editing actions ------------------------------------------------

    fn add_node(&mut self, elem: &str, at: Pos2) -> Option<u64> {
        let spec = self.cat.spec(elem);
        let x = self.snap_v(at.x - spec.size.x / 2.0);
        let y = self.snap_v(at.y - spec.size.y / 2.0);
        let count = self.diagram()?.nodes.iter().filter(|n| n.elem == elem).count() + 1;
        self.checkpoint();
        let id = self.project.new_id();
        let unnamed = matches!(
            spec.shape(),
            Shape::InitialDot | Shape::Bullseye | Shape::Bar | Shape::Dot | Shape::HollowDot | Shape::CircleX | Shape::Cross | Shape::HLine | Shape::Pin
        ) || elem.ends_with("BPGateway")
            || elem.contains("Criterion");
        let name = if unnamed { String::new() } else { format!("{} {}", spec.label, count) };
        let mut node = Node {
            id,
            elem: elem.into(),
            name,
            stereotype: String::new(),
            body: spec.body.clone(),
            doc: String::new(),
            rect: [x, y, spec.size.x, spec.size.y],
            fill: None,
            props: vec![],
            link: None,
        };
        if spec.shape() == Shape::Classifier {
            // The reference app starts small and fits the shape to its text; do the same.
            let longest = node.body.lines().chain(std::iter::once(node.name.as_str())).map(|l| l.chars().count()).max().unwrap_or(0);
            let up = |v: f32| (v / self.grid).ceil() * self.grid;
            node.rect[2] = node.rect[2].max(up(longest as f32 * 7.0 + 20.0));
            node.rect[3] = node.rect[3].max(up(render::min_height(&node, &spec)));
        }
        let container = shapes::is_container(spec.shape());
        let d = self.diagram_mut()?;
        if container {
            d.nodes.insert(0, node); // containers sit behind everything else
        } else {
            d.nodes.push(node);
        }
        self.sel = vec![id];
        self.status = format!("Added {}", spec.label);
        Some(id)
    }

    fn add_edge(&mut self, elem: &str, from: u64, to: u64) {
        let Some(kind) = self.diagram().map(|d| d.kind.clone()) else { return };
        self.checkpoint();
        let id = self.project.new_id();
        if let Some(d) = self.diagram_mut() {
            d.edges.push(Edge { id, elem: elem.into(), from, to, name: String::new(), doc: String::new(), from_label: String::new(), to_label: String::new(), route: vec![], label_offsets: Default::default(), style: None });
        }
        self.last_connector.insert(kind, elem.into());
        self.sel = vec![id];
        self.status = format!("Connected with {}", self.cat.spec(elem).label);
    }

    fn delete_selection(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        self.checkpoint();
        let sel = std::mem::take(&mut self.sel);
        if let Some(d) = self.diagram_mut() {
            d.remove(&sel);
        }
        self.status = format!("Deleted ({} brings it back)", self.keys.text(Action::Undo));
    }

    fn select_all(&mut self) {
        if let Some(d) = self.diagram() {
            self.sel = d.nodes.iter().map(|n| n.id).chain(d.edges.iter().map(|e| e.id)).collect();
        }
    }

    fn copy_selection(&mut self) {
        let Some(d) = self.diagram() else { return };
        let nodes: Vec<Node> = d.nodes.iter().filter(|n| self.sel.contains(&n.id)).cloned().collect();
        let ids: Vec<u64> = nodes.iter().map(|n| n.id).collect();
        let edges: Vec<Edge> = d.edges.iter().filter(|e| ids.contains(&e.from) && ids.contains(&e.to)).cloned().collect();
        if !nodes.is_empty() {
            self.status = format!("Copied {} shape(s)", nodes.len());
            self.clipboard = (nodes, edges);
        }
    }

    fn paste(&mut self) {
        self.paste_as("Paste");
    }

    fn paste_as(&mut self, verb: &'static str) {
        // The reference app shifts the n-th paste since a copy by 10 x n.
        let offset = PASTE_STEP;
        if self.clipboard.0.is_empty() || self.diagram().is_none() {
            return;
        }
        self.checkpoint();
        let (nodes, edges) = self.clipboard.clone();
        if nodes.len() > BIG_PASTE && !self.big_paste_quiet {
            self.big_paste = Some((verb, nodes.len()));
        }
        let mut map = HashMap::new();
        let mut new_nodes = vec![];
        for mut n in nodes {
            let id = self.project.new_id();
            map.insert(n.id, id);
            n.id = id;
            n.translate(offset, offset);
            new_nodes.push(n);
        }
        let mut new_edges = vec![];
        for mut e in edges {
            e.id = self.project.new_id();
            e.from = map[&e.from];
            e.to = map[&e.to];
            new_edges.push(e);
        }
        self.sel = new_nodes.iter().map(|n| n.id).collect();
        // The next paste lands a little further along.
        for n in &mut self.clipboard.0 {
            n.translate(offset, offset);
        }
        if let Some(d) = self.diagram_mut() {
            d.nodes.extend(new_nodes);
            d.edges.extend(new_edges);
        }
    }

    fn duplicate(&mut self) {
        self.copy_selection();
        self.paste_as("Duplicate");
    }

    fn reorder(&mut self, to_front: bool) {
        let sel = self.sel.clone();
        self.checkpoint();
        if let Some(d) = self.diagram_mut() {
            let (mut picked, rest): (Vec<Node>, Vec<Node>) = d.nodes.drain(..).partition(|n| sel.contains(&n.id));
            if to_front {
                d.nodes = rest;
                d.nodes.append(&mut picked);
            } else {
                picked.extend(rest);
                d.nodes = picked;
            }
        }
    }

    fn align(&mut self, how: &str) {
        let sel = self.sel.clone();
        let Some(d) = self.diagram() else { return };
        let rects: Vec<Rect> = d.nodes.iter().filter(|n| sel.contains(&n.id)).map(|n| n.rect()).collect();
        if rects.len() < 2 {
            return;
        }
        let b = rects.iter().copied().reduce(|a, b| a.union(b)).unwrap();
        self.checkpoint();
        let d = self.diagram_mut().unwrap();
        let mut nodes: Vec<&mut Node> = d.nodes.iter_mut().filter(|n| sel.contains(&n.id)).collect();
        match how {
            "left" => nodes.iter_mut().for_each(|n| n.rect[0] = b.left()),
            "right" => nodes.iter_mut().for_each(|n| n.rect[0] = b.right() - n.rect[2]),
            "center" => nodes.iter_mut().for_each(|n| n.rect[0] = b.center().x - n.rect[2] / 2.0),
            "top" => nodes.iter_mut().for_each(|n| n.rect[1] = b.top()),
            "bottom" => nodes.iter_mut().for_each(|n| n.rect[1] = b.bottom() - n.rect[3]),
            "middle" => nodes.iter_mut().for_each(|n| n.rect[1] = b.center().y - n.rect[3] / 2.0),
            "width" => {
                let w = nodes.iter().map(|n| n.rect[2]).fold(0.0, f32::max);
                nodes.iter_mut().for_each(|n| n.rect[2] = w);
            }
            "height" => {
                let h = nodes.iter().map(|n| n.rect[3]).fold(0.0, f32::max);
                nodes.iter_mut().for_each(|n| n.rect[3] = h);
            }
            "hspace" | "vspace" => {
                let ax = if how == "hspace" { 0 } else { 1 };
                nodes.sort_by(|a, b| a.rect[ax].total_cmp(&b.rect[ax]));
                let total: f32 = nodes.iter().map(|n| n.rect[ax + 2]).sum();
                let span = if ax == 0 { b.width() } else { b.height() };
                let gap = (span - total) / (nodes.len() - 1) as f32;
                let mut pos = if ax == 0 { b.left() } else { b.top() };
                for n in nodes.iter_mut() {
                    n.rect[ax] = pos;
                    pos += n.rect[ax + 2] + gap;
                }
            }
            _ => {}
        }
    }

    /// Arranges shapes in layers that follow the connectors (parents above children).
    fn auto_layout(&mut self) {
        let Some(d) = self.diagram() else { return };
        let movable = layout::movable(d, &self.cat);
        if movable.len() < 2 {
            return;
        }
        let origin = d.bounds().map(|b| b.min).unwrap_or(pos2(40.0, 40.0));
        let placed = layout::layered(d, &self.cat, &movable, origin, self.grid, false);
        self.checkpoint();
        if let Some(d) = self.diagram_mut() {
            for (id, x, y) in placed {
                if let Some(n) = d.node_mut(id) {
                    n.rect[0] = x;
                    n.rect[1] = y;
                }
            }
        }
        self.status = "Arranged".into();
    }

    /// Whether things may move: not with "Reduce motion", and never in a picture or a test,
    /// which show the final state at once.
    fn motion(&self) -> bool {
        !self.reduce_motion && self.screenshot_path.is_none() && !cfg!(test)
    }

    /// Bring the view to this pan and zoom: gliding there when things may move, at once
    /// otherwise, and at once in a diagram that hasn't been shown yet.
    fn glide_to(&mut self, pan: Vec2, zoom: f32, secs: f32) {
        let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let shown = self.diagram().map(|d| d.id).filter(|id| self.views.contains_key(id));
        let Some(diagram) = shown.filter(|_| self.motion()) else {
            self.set_view_state(pan, zoom);
            return;
        };
        let from = self.view_state();
        if (from.0 - pan).length() < 0.5 && (from.1 - zoom).abs() < 1e-4 {
            self.set_view_state(pan, zoom);
            return;
        }
        // A long way takes a little longer.
        let secs = if secs == GLIDE_SECS { secs + (GLIDE_LONG_SECS - GLIDE_SECS) * ((from.0 - pan).length() / 3000.0).min(1.0) } else { secs };
        self.auto_fit = None;
        self.glide = Some(Glide { diagram, from, to: (pan, zoom), start: None, secs, ease_out: secs == ZOOM_SECS });
    }

    /// Move a gliding view on by one frame. The point in the middle of the canvas travels in a
    /// straight line while the zoom changes by equal ratios, so a fit neither swings nor lurches.
    fn step_glide(&mut self, ctx: &egui::Context) {
        let Some(mut g) = self.glide.take() else { return };
        if self.diagram().map(|d| d.id) != Some(g.diagram) {
            // Another diagram was opened meanwhile: the one left behind is where it was going.
            self.views.insert(g.diagram, g.to);
            return;
        }
        let now = ctx.input(|i| i.time);
        let start = *g.start.get_or_insert(now);
        let t = ((now - start) as f32 / g.secs).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.views.insert(g.diagram, g.to);
            return;
        }
        let e = if g.ease_out { ease_out_cubic(t) } else { ease_in_out_cubic(t) };
        let half = self.canvas_rect.size() / 2.0;
        let middle = |(pan, zoom): (Vec2, f32)| (half - pan) / zoom;
        let zoom = g.from.1 * (g.to.1 / g.from.1).powf(e);
        let at = middle(g.from) + (middle(g.to) - middle(g.from)) * e;
        self.views.insert(g.diagram, (half - at * zoom, zoom));
        self.glide = Some(g);
        ctx.request_repaint();
    }

    /// Fade in what was just drawn on `layer` (the search, a dialog) from the frame it first
    /// appears: straight from clear to full, as the reference app's one fade runs
    /// (alpha = 100 - elapsed * 100 / duration, the other way round).
    fn fade_in(&mut self, ctx: &egui::Context, key: &'static str, layer: egui::LayerId) {
        let now = ctx.input(|i| i.time);
        let start = self.fades.get(key).filter(|(_, frame)| frame + 1 >= self.frames).map_or(now, |(start, _)| *start);
        self.fades.insert(key, (start, self.frames));
        let alpha = (now - start) as f32 / FADE_SECS;
        if self.motion() && alpha < 1.0 {
            fade_layer(ctx, layer, alpha);
            ctx.request_repaint();
        }
    }

    /// Where the diagram fits in the window as the reference app fits it:
    /// pad the area by 1/20 of its size on each side, scale so it fits, centre it.
    fn fit_target(&self) -> Option<(Vec2, f32)> {
        let Some(b) = self.diagram().and_then(|d| d.bounds()) else { return Some((vec2(40.0, 40.0), 1.0)) };
        let b = b.expand2(b.size() / 20.0);
        let avail = self.canvas_rect.size();
        if avail.x <= 0.0 || avail.y <= 0.0 || b.width() <= 0.0 || b.height() <= 0.0 {
            return None;
        }
        let zoom = (avail.x / b.width()).min(avail.y / b.height()).clamp(ZOOM_MIN, ZOOM_MAX);
        Some((avail / 2.0 - b.center().to_vec2() * zoom, zoom))
    }

    /// Fit the diagram in the window, at once.
    fn fit_view(&mut self) {
        if let Some((pan, zoom)) = self.fit_target() {
            self.set_view_state(pan, zoom);
        }
    }

    /// Fit the diagram in the window when asked to: the view glides there.
    fn fit_glide(&mut self) {
        if let Some((pan, zoom)) = self.fit_target() {
            self.glide_to(pan, zoom, GLIDE_SECS);
        }
    }

    fn zoom_by(&mut self, factor: f32, around: Option<Pos2>) {
        let (_, zoom) = self.view_state();
        self.zoom_to(zoom * factor, around);
    }

    /// Zoom In / Zoom Out as in the reference app: a fixed step of 0.1, within the zoom limits,
    /// about the middle of the canvas. A step taken while the last one still eases adds to it.
    fn zoom_step(&mut self, up: bool) {
        let here = self.diagram().map(|d| d.id);
        let (pan, zoom) = self.glide.as_ref().filter(|g| Some(g.diagram) == here).map_or_else(|| self.view_state(), |g| g.to);
        let new_zoom = whole_percent(if up { zoom + ZOOM_STEP } else { zoom - ZOOM_STEP }).clamp(ZOOM_MIN, ZOOM_MAX);
        let local = self.canvas_rect.size() / 2.0;
        self.glide_to(local - (local - pan) * (new_zoom / zoom), new_zoom, ZOOM_SECS);
    }

    fn zoom_to(&mut self, new_zoom: f32, around: Option<Pos2>) {
        let (pan, zoom) = self.view_state();
        let new_zoom = new_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let around = around.unwrap_or(self.canvas_rect.center());
        let local = around - self.canvas_rect.min;
        let new_pan = local - (local - pan) * (new_zoom / zoom);
        self.set_view_state(new_pan, new_zoom);
    }

    // ----- hit testing ----------------------------------------------------

    fn hit(&self, p: Pos2) -> Hit {
        let Some(d) = self.diagram() else { return Hit::None };
        let view = self.view();
        let tol = 6.0 / view.zoom;
        let near = |a: Pos2, px: f32| (view.to_screen(a) - view.to_screen(p)).length() < px;
        // The end dots of a single selected connector come first: they can be dragged to another shape.
        if self.sel.len() == 1 && self.tool == Tool::Select {
            if let Some(path) = d.edge(self.sel[0]).and_then(|e| render::edge_path(d, e, &self.cat)) {
                for (end, at) in [(0, path[0]), (1, path[path.len() - 1])] {
                    if near(at, 8.0) {
                        return Hit::End(self.sel[0], end);
                    }
                }
            }
        }
        // Handles of a single selected node come first.
        if self.sel.len() == 1 {
            if let Some(n) = d.node(self.sel[0]) {
                if self.tool == Tool::Select && near(connector_handle(n.rect()), 9.0) {
                    return Hit::Connector(n.id);
                }
                for (i, h) in handles(n.rect()).iter().enumerate() {
                    if near(*h, 7.0) {
                        return Hit::Handle(n.id, i);
                    }
                }
            }
        }
        // Connector texts sit on top of everything, so they can be picked up and moved.
        if self.tool == Tool::Select {
            for e in d.edges.iter().rev() {
                if let Some(l) = render::edge_labels(d, e, &self.cat).into_iter().find(|l| l.rect().expand(tol * 0.5).contains(p)) {
                    return Hit::Label(e.id, l.slot);
                }
            }
        }
        for n in d.nodes.iter().rev() {
            let r = n.rect();
            let shape = self.cat.spec(&n.elem).shape();
            if !node_contains(shape, r, p, tol) {
                continue;
            }
            // Edges drawn over a big container win over the container itself.
            if shapes::is_container(shape) {
                if let Some(e) = self.edge_at(d, p, tol) {
                    return Hit::Edge(e);
                }
            }
            return Hit::Node(n.id);
        }
        self.edge_at(d, p, tol).map(Hit::Edge).unwrap_or(Hit::None)
    }

    /// The node under `p` for dropping a connector: anywhere inside counts, containers too.
    fn drop_target(&self, p: Pos2) -> Option<u64> {
        let d = self.diagram()?;
        d.nodes.iter().rev().find(|n| n.rect().expand(4.0).contains(p)).map(|n| n.id)
    }

    /// Moves a connector's start (`end` 0) or end (1) to `p` on the shape `target`. The connector
    /// keeps its bends; the moved end is stored where it was dropped, and drawing puts it on the
    /// shape's outline, so an end always touches a shape.
    fn move_edge_end(&mut self, id: u64, end: usize, p: Pos2, target: u64) {
        let Some(d) = self.diagram() else { return };
        let Some(e) = d.edge(id) else { return };
        let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { return };
        // The route in diagram coordinates (the same rule as `Edge::route`).
        let mut pts: Vec<Pos2> = if e.route.len() >= 2 {
            let n = e.route.len();
            e.route.iter().enumerate().map(|(i, q)| (if i + 1 == n { b.rect().min } else { a.rect().min }) + vec2(q[0], q[1])).collect()
        } else {
            match render::edge_path(d, e, &self.cat) {
                Some(path) => vec![path[0], path[path.len() - 1]],
                None => return,
            }
        };
        let (from, to) = if end == 0 { (target, e.to) } else { (e.from, target) };
        let last = pts.len() - 1;
        pts[if end == 0 { 0 } else { last }] = p;
        let (Some(fa), Some(fb)) = (d.node(from).map(|n| n.rect().min), d.node(to).map(|n| n.rect().min)) else { return };
        let route: Vec<[f32; 2]> = pts.iter().enumerate().map(|(i, q)| { let o = *q - if i == last { fb } else { fa }; [o.x, o.y] }).collect();
        self.checkpoint();
        self.update_edge(id, |e| {
            e.from = from;
            e.to = to;
            e.route = route;
        });
    }

    fn edge_at(&self, d: &Diagram, p: Pos2, tol: f32) -> Option<u64> {
        d.edges.iter().rev().find_map(|e| {
            let path = render::edge_path(d, e, &self.cat)?;
            path.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) < tol.max(4.0)).then_some(e.id)
        })
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    /// For pictures of the interface: the pointer rests where `--hover` put it.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(at) = self.hover_at {
            raw.events.push(egui::Event::PointerMoved(at));
        }
        // One click, once the window has settled and well before the picture is taken.
        if let Some(pos) = self.click_at {
            if self.frames == 60 || self.frames == 61 {
                raw.events.push(egui::Event::PointerMoved(pos));
                raw.events.push(egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed: self.frames == 60, modifiers: egui::Modifiers::NONE });
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let exe = self.update.as_ref().and_then(|u| u.exe.clone());
        if let (true, Some(exe)) = (self.restart, exe) {
            let mut cmd = std::process::Command::new(exe);
            cmd.args(self.path.iter());
            if let Err(e) = cmd.spawn() {
                eprintln!("couldn't start the new version: {e}");
            }
        }
    }
}

impl App {
    /// One frame of the whole window.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.system_theme {
            if let Some(theme) = ctx.system_theme() {
                self.dark = theme == egui::Theme::Dark;
            }
        }
        if ctx.zoom_factor() != self.ui_scale {
            ctx.set_zoom_factor(self.ui_scale);
        }
        self.autosave(&ctx);
        theme::set_dark(self.dark);
        theme::set_look(self.look);
        let look = (self.dark, self.motion(), self.look);
        if self.style_applied != Some(look) {
            apply_style(&ctx, self.dark, self.motion());
            self.style_applied = Some(look);
        }
        self.frames += 1;
        self.handle_close(&ctx);
        self.handle_shortcuts(&ctx);
        self.handle_capture(&ctx);
        self.poll_file_window(&ctx);
        if std::mem::take(&mut self.close_now) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // The window's title goes to the system only when it changes, not every frame.
        let title = format!("{}{} — VisualCraft", if self.dirty() { "● " } else { "" }, self.project.name);
        if self.window_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }

        // A message is shown as a toast from the moment it changes.
        if self.status != self.toast {
            self.toast = self.status.clone();
            self.toast_at = ctx.input(|i| i.time);
        }

        let wide = ctx.content_rect().width() >= 1100.0;
        // The bar on top and the status line below run the full width; the sidebar and the
        // properties are rounded cards that float on a backdrop, which also lies under the canvas.
        let dark = self.dark;
        let bare = |left: i8, right: i8| egui::Frame::new().inner_margin(egui::Margin { left, right, top: 0, bottom: 0 });
        let (from, to) = theme::backdrop(dark);
        theme::paint_diagonal(ui.painter(), ctx.content_rect(), from, to);
        egui::Panel::top("menu").show_separator_line(false).frame(bare(14, 10)).exact_size(44.0).show(ui, |ui| {
            let whole = ui.max_rect().expand2(vec2(14.0, 0.0)).with_min_x(0.0).with_max_x(ui.ctx().content_rect().right());
            theme::paint_gradient(ui.painter(), whole, &theme::bar_fill(dark));
            self.top_bar(ui)
        });
        egui::Panel::bottom("status").show_separator_line(false).frame(bare(12, 10)).exact_size(28.0).show(ui, |ui| self.status_bar(ui));
        self.board_and_bars(ui, &ctx, wide);
        self.open_props_for_selection();

        self.new_diagram_window(&ctx);
        self.find_window(&ctx);
        self.settings_window(&ctx);
        self.shortcuts_window(&ctx);
        self.help_window(&ctx);
        self.rename_window(&ctx);
        self.pdf_window(&ctx);
        self.confirm_window(&ctx);
        self.big_paste_window(&ctx);

        if self.screenshot_path.is_some() {
            // Keep drawing even when the window isn't focused, so the picture always comes.
            ctx.request_repaint();
        }
    }
}

impl App {
    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() && self.screenshot_path.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Pending::Quit;
        }
    }

    fn handle_capture(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.screenshot_path.clone() {
            if self.frames == 120 && self.capture.is_none() {
                self.capture = Some((Capture::Window(path), 0));
            }
        }
        // Count down a few frames so the view settles, then ask for the pixels once.
        if let Some((_, wait)) = &mut self.capture {
            if *wait > 0 && *wait != u32::MAX {
                *wait -= 1;
            } else if *wait == 0 {
                *wait = u32::MAX;
                let slot = self.captured.clone();
                let ctx2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    *slot.lock().unwrap() = Some(img);
                    ctx2.request_repaint();
                });
            }
            ctx.request_repaint();
        }
        let img = self.captured.lock().unwrap().take();
        if let Some(img) = img {
            let ppp = ctx.pixels_per_point();
            match self.capture.take() {
                Some((Capture::Window(path), _)) => {
                    if let Err(e) = save_png(&img, None, &path) {
                        eprintln!("screenshot failed: {e}");
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Some((Capture::Canvas(path), _)) => {
                    let crop = Rect::from_min_max((self.canvas_rect.min.to_vec2() * ppp).to_pos2(), (self.canvas_rect.max.to_vec2() * ppp).to_pos2());
                    self.status = match save_png(&img, Some(crop), &path) {
                        Ok(()) => format!("Exported {}", path.display()),
                        Err(e) => format!("Couldn't export: {e}"),
                    };
                    self.hide_selection = false;
                }
                None => {}
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // While the shortcuts window waits for a new combination, keys go to it alone.
        if self.capturing.is_some() {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let busy = typing || self.editing.is_some() || self.find.is_some();
        for action in self.keys.pressed(ctx, busy) {
            match action {
                Action::Save => self.save(false, Pending::None),
                Action::SaveAs => self.save(true, Pending::None),
                Action::Export => self.export_png(),
                Action::Open => self.request(Pending::Open(None)),
                Action::New => self.open_new_diagram(),
                Action::Find => self.open_find(""),
                Action::Shortcuts => self.shortcuts_open = !self.shortcuts_open,
                Action::TextPane => self.toggle_text_pane(),
                Action::Sidebar => self.hide_left = !self.hide_left,
                Action::Properties => self.hide_right = !self.hide_right,
                Action::Back => self.go_back(),
                Action::Undo => self.do_undo(),
                Action::Redo => self.do_redo(),
                Action::Copy => self.copy_selection(),
                Action::Cut => {
                    self.copy_selection();
                    self.delete_selection();
                }
                Action::Paste => self.paste(),
                Action::Duplicate => self.duplicate(),
                Action::SelectAll => self.select_all(),
                Action::ActualSize => {
                    let (pan, _) = self.view_state();
                    self.set_view_state(pan, 1.0);
                }
                Action::Fit => self.fit_glide(),
                Action::ZoomIn => self.zoom_step(true),
                Action::ZoomOut => self.zoom_step(false),
            }
        }
        if busy {
            return;
        }
        let (del, esc, f2) = ctx.input(|i| (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace), i.key_pressed(Key::Escape), i.key_pressed(Key::F2)));
        if del {
            self.delete_selection();
        }
        if esc {
            self.tool = Tool::Select;
            self.drag = Drag::None;
            self.sel.clear();
        }
        if f2 {
            self.start_editing_selected();
        }
        let step = if self.snap { self.grid } else { 1.0 };
        let nudge = ctx.input(|i| {
            let mut v = Vec2::ZERO;
            if i.key_pressed(Key::ArrowLeft) {
                v.x -= step;
            }
            if i.key_pressed(Key::ArrowRight) {
                v.x += step;
            }
            if i.key_pressed(Key::ArrowUp) {
                v.y -= step;
            }
            if i.key_pressed(Key::ArrowDown) {
                v.y += step;
            }
            v
        });
        if nudge != Vec2::ZERO && !self.sel.is_empty() {
            self.checkpoint();
            let sel = self.sel.clone();
            if let Some(d) = self.diagram_mut() {
                for n in d.nodes.iter_mut().filter(|n| sel.contains(&n.id)) {
                    n.translate(nudge.x, nudge.y);
                }
            }
        }
    }

    fn start_editing_selected(&mut self) {
        if self.sel.len() != 1 {
            return;
        }
        let id = self.sel[0];
        let Some(d) = self.diagram() else { return };
        let text = d.node(id).map(|n| n.name.clone()).or_else(|| d.edge(id).map(|e| e.name.clone()));
        if let Some(t) = text {
            self.editing = Some((id, t));
        }
    }

    fn open_new_diagram(&mut self) {
        let family = self.diagram().and_then(|d| self.cat.diagram(&d.kind)).map(|t| t.family.clone()).unwrap_or_else(|| "UML".into());
        self.new_diagram = Some(NewDiagram { family, query: String::new(), name: String::new(), chosen: None });
    }

    // ----- panels ---------------------------------------------------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        use egui::containers::menu::MenuButton;
        fn menu(label: &str) -> MenuButton<'_> {
            MenuButton::from_button(egui::Button::new(RichText::new(label).size(14.0)).frame_when_inactive(false))
        }
        let dark = self.dark;
        ui.horizontal_centered(|ui| {
            // Buttons on the bar: a wash of white, not the panel's fill.
            let base = theme::bar_wash(dark);
            let v = ui.visuals_mut();
            let wash = |a: u16| Color32::from_rgba_unmultiplied(255, 255, 255, a.min(255) as u8);
            for (w, more) in [(&mut v.widgets.inactive, 0), (&mut v.widgets.hovered, 14), (&mut v.widgets.active, 30), (&mut v.widgets.open, 14)] {
                w.weak_bg_fill = wash(base + more);
                w.bg_fill = wash(base + more);
                w.bg_stroke = Stroke::new(1.0, wash(base + 60));
            }
            // Under the pointer a bar button is a plain tint, with no edge.
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            // The names of the menus are a quiet grey, full ink under the pointer and while open.
            v.widgets.inactive.fg_stroke.color = theme::bar_ink(dark);
            ui.spacing_mut().item_spacing.x = 2.0;
            let (logo, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            paint_logo(ui.painter(), logo, dark);
            ui.add_space(8.0);
            menu("File").ui(ui, |ui| self.file_menu(ui));
            menu("Edit").ui(ui, |ui| self.edit_menu(ui));
            menu("View").ui(ui, |ui| {
                if ui.add(egui::Button::new("Zoom in").shortcut_text(self.keys.text(Action::ZoomIn))).clicked() {
                    self.zoom_step(true);
                }
                if ui.add(egui::Button::new("Zoom out").shortcut_text(self.keys.text(Action::ZoomOut))).clicked() {
                    self.zoom_step(false);
                }
                if ui.add(egui::Button::new("Actual size").shortcut_text(self.keys.text(Action::ActualSize))).clicked() {
                    let (p, _) = self.view_state();
                    self.set_view_state(p, 1.0);
                }
                if ui.add(egui::Button::new("Fit diagram").shortcut_text(self.keys.text(Action::Fit))).clicked() {
                    self.fit_glide();
                }
                ui.separator();
                check(ui, &mut self.show_grid, "Show grid");
                check(ui, &mut self.snap, "Snap to grid");
                check(ui, &mut self.align_guides, "Alignment guides").on_hover_text("Shapes you move or resize catch on the edges, centres and equal gaps of the shapes around them. Hold Alt to move freely.");
                check(ui, &mut self.show_minimap, "Minimap").on_hover_text(MINIMAP_TIP);
                toggle_shown(ui, &mut self.hide_left, "Show sidebar", &self.keys.text(Action::Sidebar));
                toggle_shown(ui, &mut self.hide_right, "Show properties panel", &self.keys.text(Action::Properties));
                let mut text = self.text.open;
                if check(ui, &mut text, "Text editor").on_hover_text(format!("The diagram as Mermaid or PlantUML, editable both ways ({})", self.keys.text(Action::TextPane))).changed() {
                    self.toggle_text_pane();
                }
                check(ui, &mut self.show_props, "Always show properties");
                check(ui, &mut self.scroll_zooms, "Scroll zooms (touchpad)").on_hover_text("Two-finger scrolling up and down zooms; Shift + scroll pans. Ctrl + scroll always zooms.");
                check(ui, &mut self.dark, "Dark mode");
                ui.separator();
                if ui.add(egui::Button::new("Keyboard shortcuts…").shortcut_text(self.keys.text(Action::Shortcuts))).clicked() {
                    self.shortcuts_open = true;
                }
                if ui.button("Settings…").clicked() {
                    self.settings_open = true;
                }
            });
            menu("Arrange").ui(ui, |ui| self.arrange_menu(ui));
            menu("Help").ui(ui, |ui| self.help_menu(ui));

            // The buttons on the right always fit; "Unsaved changes" only gets the room that is
            // left. (Measured from the cursor: a row's available width can be the whole row.)
            const ACTIONS: f32 = 390.0;
            const UNSAVED: f32 = 124.0;
            let unsaved = self.dirty() && ui.max_rect().right() - ui.cursor().left() - ACTIONS > UNSAVED;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.save_group(ui, unsaved));
        });
    }

    /// The right end of the bar, laid out right to left: the two layout icons, the unsaved note,
    /// then redo and undo. (Save and Export are in the File menu; find, shortcuts and settings
    /// are on the rail.)
    fn save_group(&mut self, ui: &mut egui::Ui, unsaved: bool) {
        ui.spacing_mut().item_spacing.x = 6.0;
        let dark = self.dark;
        self.layout_toggles(ui);
        ui.add_space(4.0);
        let (bar, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
        ui.painter().vline(bar.center().x, bar.y_range(), Stroke::new(1.0, theme::edge(dark)));
        ui.add_space(4.0);
        if unsaved {
            ui.add_space(4.0);
            ui.label(RichText::new("Unsaved changes").size(13.0).color(theme::bar_muted(dark))).on_hover_text(format!("File > Save ({})", self.keys.text(Action::Save)));
            ui.add_space(8.0);
        }
        ui.spacing_mut().item_spacing.x = 2.0;
        if icon_button(ui, Icon::Redo, !self.redo.is_empty(), &format!("Redo ({})", self.keys.text(Action::Redo)), None).clicked() {
            self.do_redo();
        }
        if icon_button(ui, Icon::Undo, !self.undo.is_empty(), &format!("Undo ({})", self.keys.text(Action::Undo)), None).clicked() {
            self.do_undo();
        }
        self.project_chip(ui);
    }

    /// The open project's name, in a small pill on the bar.
    fn project_chip(&mut self, ui: &mut egui::Ui) {
        const WIDEST: f32 = 220.0;
        let dark = self.dark;
        ui.add_space(10.0);
        let text = egui::WidgetText::from(RichText::new(&self.project.name).size(13.0).color(theme::bar_ink(dark)));
        let galley = text.into_galley(ui, Some(egui::TextWrapMode::Truncate), WIDEST, egui::TextStyle::Body);
        let (r, resp) = ui.allocate_exact_size(galley.size() + vec2(20.0, 8.0), Sense::hover());
        ui.painter().rect(r, 6.0, theme::card_fill(dark), Stroke::new(1.0, theme::card_rim(dark)), egui::StrokeKind::Inside);
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, theme::bar_ink(dark));
        resp.on_hover_text(format!("Project: {}", self.project.name));
    }

    /// Every way out of VisualCraft in one place: pictures and other diagram formats.
    fn export_menu(&mut self, ui: &mut egui::Ui) {
        if ui.add(egui::Button::new("Picture (PNG)…").shortcut_text(self.keys.text(Action::Export))).clicked() {
            self.export_png();
            ui.close();
        }
        if ui.button("Drawing (SVG)…").clicked() {
            self.export_svg();
            ui.close();
        }
        if ui.button("PDF…").clicked() {
            self.pdf_export = Some(PdfExport::default());
            ui.close();
        }
        ui.separator();
        if ui.button("VPP project (.vpp, all diagrams)…").clicked() {
            let name = format!("{}.vpp", sanitize(&self.project.name));
            self.ask_file(Picked::Vpp, move || rfd::FileDialog::new().add_filter("VPP project", &["vpp"]).set_file_name(name).save_file());
            ui.close();
        }
        for f in interop::Format::EXPORT {
            let what = if matches!(f, interop::Format::DrawIo | interop::Format::Xmi) { "all diagrams" } else { "this diagram" };
            if ui.button(format!("{} ({what})…", f.label())).clicked() {
                self.export_as(f);
                ui.close();
            }
        }
    }

    fn file_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("New project").clicked() {
            self.request(Pending::New);
            ui.close();
        }
        if ui.add(egui::Button::new("Open… (also .vpp, Mermaid, PlantUML, draw.io, XMI, DOT, SQL)").shortcut_text(self.keys.text(Action::Open))).clicked() {
            self.request(Pending::Open(None));
            ui.close();
        }
        ui.menu_button("Import from code…", |ui| {
            let exts: Vec<&str> = interop::code::Lang::ALL.iter().flat_map(|l| l.extensions().iter().copied()).collect();
            if ui.button("Source file (Java, Python, TypeScript)…").clicked() {
                self.ask_file(Picked::Code, move || rfd::FileDialog::new().add_filter("Source code", &exts).pick_file());
                ui.close();
            }
            if ui.button("Folder (read recursively)…").clicked() {
                self.ask_file(Picked::Code, || rfd::FileDialog::new().pick_folder());
                ui.close();
            }
        });
        ui.menu_button("Open recent", |ui| {
            if self.recent.is_empty() {
                ui.label("Nothing yet");
            }
            for p in self.recent.clone() {
                if ui.button(p.display().to_string()).clicked() {
                    self.request(Pending::Open(Some(p)));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.add(egui::Button::new("Save").shortcut_text(self.keys.text(Action::Save))).clicked() {
            self.save(false, Pending::None);
            ui.close();
        }
        if ui.add(egui::Button::new("Save as…").shortcut_text(self.keys.text(Action::SaveAs))).clicked() {
            self.save(true, Pending::None);
            ui.close();
        }
        ui.separator();
        ui.menu_button("Export", |ui| self.export_menu(ui));
        ui.menu_button("Export to code…", |ui| {
            for lang in interop::code::Lang::ALL {
                if ui.button(format!("{} (one file per class)…", lang.label())).clicked() {
                    self.ask_file(Picked::WriteCode(lang), || rfd::FileDialog::new().pick_folder());
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button("Quit").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    }

    fn edit_menu(&mut self, ui: &mut egui::Ui) {
        let has_sel = !self.sel.is_empty();
        if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo").shortcut_text(self.keys.text(Action::Undo))).clicked() {
            self.do_undo();
        }
        if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo").shortcut_text(self.keys.text(Action::Redo))).clicked() {
            self.do_redo();
        }
        ui.separator();
        if ui.add_enabled(has_sel, egui::Button::new("Cut").shortcut_text(self.keys.text(Action::Cut))).clicked() {
            self.copy_selection();
            self.delete_selection();
            ui.close();
        }
        if ui.add_enabled(has_sel, egui::Button::new("Copy").shortcut_text(self.keys.text(Action::Copy))).clicked() {
            self.copy_selection();
            ui.close();
        }
        if ui.add_enabled(!self.clipboard.0.is_empty(), egui::Button::new("Paste").shortcut_text(self.keys.text(Action::Paste))).clicked() {
            self.paste();
            ui.close();
        }
        if ui.add_enabled(has_sel, egui::Button::new("Duplicate").shortcut_text(self.keys.text(Action::Duplicate))).clicked() {
            self.duplicate();
            ui.close();
        }
        if ui.add_enabled(has_sel, egui::Button::new("Delete").shortcut_text("Del")).clicked() {
            self.delete_selection();
            ui.close();
        }
        ui.separator();
        if ui.add(egui::Button::new("Select all").shortcut_text(self.keys.text(Action::SelectAll))).clicked() {
            self.select_all();
            ui.close();
        }
        if ui.add_enabled(self.sel.len() == 1, egui::Button::new("Rename").shortcut_text("F2")).clicked() {
            self.start_editing_selected();
            ui.close();
        }
        ui.separator();
        if ui.add(egui::Button::new("Find…").shortcut_text(self.keys.text(Action::Find))).clicked() {
            self.open_find("");
            ui.close();
        }
    }

    fn arrange_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Tidy up layout").clicked() {
            self.auto_layout();
            ui.close();
        }
        ui.separator();
        for (label, how) in [
            ("Align left", "left"), ("Align centre", "center"), ("Align right", "right"),
            ("Align top", "top"), ("Align middle", "middle"), ("Align bottom", "bottom"),
            ("Same width", "width"), ("Same height", "height"),
            ("Space evenly across", "hspace"), ("Space evenly down", "vspace"),
        ] {
            if ui.add_enabled(self.sel.len() > 1, egui::Button::new(label)).clicked() {
                self.align(how);
            }
        }
        ui.separator();
        if ui.add_enabled(!self.sel.is_empty(), egui::Button::new("Bring to front")).clicked() {
            self.reorder(true);
        }
        if ui.add_enabled(!self.sel.is_empty(), egui::Button::new("Send to back")).clicked() {
            self.reorder(false);
        }
    }

    /// What is open on the left, Fit on the right. (The zoom is a pill on the board.)
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let grey = muted(self.dark);
        ui.horizontal_centered(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().button_padding = vec2(7.0, 2.0);
                let text = |ui: &mut egui::Ui, label: String, tip: &str| ui.add(egui::Button::new(RichText::new(label).size(12.5).color(grey)).frame_when_inactive(false)).on_hover_text(tip).clicked();
                if text(ui, "Fit".into(), &format!("Fit diagram ({})", self.keys.text(Action::Fit))) {
                    self.fit_glide();
                }
                self.update_notice(ui);
                ui.add_space(12.0);
                // Whatever room is left goes to the summary, cut short on small windows.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut line = match self.diagram() {
                        Some(d) => format!("{} shapes · {} connectors", d.nodes.len(), d.edges.len()),
                        None => "No diagram open".to_string(),
                    };
                    // The diagram type stands in a small pill.
                    if let Some(d) = self.diagram() {
                        let (fill, words) = theme::chip(self.dark);
                        let kind = kind_sentence(&d.kind);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        pill(ui, RichText::new(kind).size(12.0).color(words), fill, 10);
                    }
                    // While a shape or connector is being placed, say how to finish.
                    match &self.tool {
                        Tool::Select => {}
                        Tool::Place(e) => line += &format!("  ·  Click the canvas to place a {} · Shift keeps the tool · Esc cancels", self.cat.spec(e).label),
                        Tool::Connect(e) => line += &format!("  ·  Drag from one shape to another to draw a {} · Esc cancels", self.cat.spec(e).label),
                    }
                    ui.add(egui::Label::new(RichText::new(line).size(12.5).color(grey)).truncate());
                });
            });
        });
    }

    /// The status line's word on a newer version: install it, restart into it, or read about it.
    fn update_notice(&mut self, ui: &mut egui::Ui) {
        use crate::update::State;
        let Some(updater) = &self.update else { return };
        let state = updater.state();
        let link = |ui: &mut egui::Ui, label: String, color: Color32, tip: &str| {
            ui.add_space(12.0);
            ui.add(egui::Button::new(RichText::new(label).size(12.5).color(color).strong()).frame_when_inactive(false)).on_hover_text(tip).clicked()
        };
        match state {
            // Nothing is said about a check at start that found nothing; one asked for is answered.
            State::Checking | State::UpToDate if !self.update_asked => {}
            State::Checking => {
                ui.add_space(12.0);
                ui.label(RichText::new("Checking for updates…").size(12.5).color(muted(self.dark)));
            }
            State::UpToDate => {
                ui.add_space(12.0);
                ui.label(RichText::new(format!("VisualCraft {} is the newest version", env!("CARGO_PKG_VERSION"))).size(12.5).color(muted(self.dark)));
            }
            State::Available(r) if r.installable() => {
                if link(ui, format!("Update to {}", r.version), accent(), "Download and install the new version") {
                    updater.install();
                }
            }
            State::Available(r) => {
                if link(ui, format!("Version {} is out", r.version), accent(), "Open the release page (update with your package manager)") {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&r.page));
                }
            }
            State::Downloading(r) => {
                ui.add_space(12.0);
                ui.spinner();
                ui.label(RichText::new(format!("Downloading {} ", r.version)).size(12.5).color(muted(self.dark)));
            }
            State::Installed(r) => {
                if link(ui, format!("Restart to use {}", r.version), accent(), "Close VisualCraft and start the new version") {
                    self.restart = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            State::Failed { release, error } => {
                let tip = format!("Update failed: {error}. Click to download it from GitHub instead.");
                if link(ui, "Update failed".into(), Color32::from_rgb(220, 38, 38), &tip) {
                    let page = release.map_or("https://github.com/Zer0Hiro/VisualCraft/releases".to_string(), |r| r.page);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
        }
    }

    /// The list of diagrams: click to open, right-click to rename, duplicate or delete.
    fn diagram_rows(&mut self, ui: &mut egui::Ui, max_h: f32) {
        let mut select = None;
        let mut action: Option<(&str, usize)> = None;
        let filter = self.diagram_query.to_lowercase();
        egui::ScrollArea::vertical().id_salt("diagrams").max_height(max_h).show(ui, |ui| {
            for (i, d) in self.project.diagrams.iter().enumerate() {
                if !filter.is_empty() && !d.name.to_lowercase().contains(&filter) {
                    continue;
                }
                let family = family_colour(self.cat.diagram(&d.kind).map_or("", |k| k.family.as_str()));
                let r = chrome::diagram_row(ui, i == self.current, &d.kind, &d.name, family).on_hover_text(&d.kind);
                if r.clicked() {
                    select = Some(i);
                }
                if r.double_clicked() {
                    action = Some(("rename", i));
                }
                r.context_menu(|ui| {
                    if ui.button("Rename…").clicked() {
                        action = Some(("rename", i));
                        ui.close();
                    }
                    if ui.button("Duplicate").clicked() {
                        action = Some(("dup", i));
                        ui.close();
                    }
                    if ui.button("Delete").clicked() {
                        action = Some(("del", i));
                        ui.close();
                    }
                });
            }
            if self.project.diagrams.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("No diagrams yet").weak());
                });
            }
        });
        if let Some(i) = select {
            if i != self.current {
                self.current = i;
                self.sel.clear();
                self.tool = Tool::Select;
            }
        }
        match action {
            Some(("rename", i)) => self.rename_diagram = Some((i, self.project.diagrams[i].name.clone())),
            Some(("dup", i)) => {
                self.checkpoint();
                let mut d = self.project.diagrams[i].clone();
                d.id = self.project.new_id();
                d.name = format!("{} copy", d.name);
                self.project.diagrams.insert(i + 1, d);
                self.current = i + 1;
            }
            Some(("del", i)) => {
                self.checkpoint();
                let gone = self.project.diagrams.remove(i).id;
                for n in self.project.diagrams.iter_mut().flat_map(|d| d.nodes.iter_mut()).filter(|n| n.link == Some(gone)) {
                    n.link = None;
                }
                self.back.retain(|&b| b != gone);
                self.after_history();
                self.status = format!("Diagram deleted ({} brings it back)", self.keys.text(Action::Undo));
            }
            _ => {}
        }
    }

    /// A shape picked in the list becomes the tool.
    fn pick_shape(&mut self, e: String) {
        {
            let spec = self.cat.spec(&e);
            self.tool = if spec.is_edge() {
                if let Some(d) = self.diagram() {
                    self.last_connector.insert(d.kind.clone(), e.clone());
                }
                Tool::Connect(e)
            } else {
                Tool::Place(e)
            };
        }
    }


    fn right_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.diagram().is_none() {
                ui.label(RichText::new("No diagram open").weak());
                return;
            }
            // What is selected comes first; the diagram's own settings are always underneath.
            let selection = self.selection_properties(ui);
            if selection {
                ui.add_space(14.0);
                ui.separator();
                ui.add_space(12.0);
            }
            self.diagram_properties(ui, !selection);
            ui.add_space(12.0);
        });
    }

    /// Whether the selection has properties of its own: one shape, one connector, or several.
    fn has_selection_properties(&self) -> bool {
        let Some(d) = self.diagram() else { return false };
        match self.sel[..] {
            [] => false,
            [id] => d.node(id).is_some() || d.edges.iter().any(|e| e.id == id),
            _ => true,
        }
    }

    /// The properties of what is selected; false when nothing with properties is.
    fn selection_properties(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(d) = self.diagram() else { return false };
        match self.sel[..] {
            [id] if d.node(id).is_some() => self.node_properties(ui, id),
            [id] if d.edges.iter().any(|e| e.id == id) => self.edge_properties(ui, id),
            [_, _, ..] => self.multi_properties(ui, self.sel.len()),
            _ => return false,
        }
        true
    }

    fn multi_properties(&mut self, ui: &mut egui::Ui, count: usize) {
        props_header(ui, "Selection", count);
        field_label(ui, "Align");
        egui::Grid::new("align").num_columns(3).show(ui, |ui| {
            let buttons = [("Left", "left"), ("Centre", "center"), ("Right", "right"), ("Top", "top"), ("Middle", "middle"), ("Bottom", "bottom")];
            for (i, (label, how)) in buttons.iter().enumerate() {
                if ui.button(*label).clicked() {
                    self.align(how);
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        field_label(ui, "Size");
        ui.horizontal(|ui| {
            if ui.button("Same width").clicked() {
                self.align("width");
            }
            if ui.button("Same height").clicked() {
                self.align("height");
            }
        });
        field_label(ui, "Spacing");
        ui.horizontal(|ui| {
            if ui.button("Space across").clicked() {
                self.align("hspace");
            }
            if ui.button("Space down").clicked() {
                self.align("vspace");
            }
        });
        ui.add_space(10.0);
        if ui.button("Delete selected").clicked() {
            self.delete_selection();
        }
    }

    /// The DIAGRAM section: its connector style and the grid. With nothing selected (`full`) it
    /// also holds the diagram's and the project's names.
    fn diagram_properties(&mut self, ui: &mut egui::Ui, full: bool) {
        section(ui, "Diagram");
        ui.add_space(4.0);
        if full {
            self.name_fields(ui);
        }
        self.diagram_settings(ui);
    }

    /// What the open diagram and its project are called.
    fn name_fields(&mut self, ui: &mut egui::Ui) {
        let idx = self.current;
        field_label(ui, "Name");
        let mut name = self.project.diagrams[idx].name.clone();
        let r = ui.add(field(&mut name));
        self.text_changed(r, |app| app.project.diagrams[idx].name = name);
        field_label(ui, "Project");
        let mut pname = self.project.name.clone();
        let r = ui.add(field(&mut pname));
        self.text_changed(r, |app| app.project.name = pname);
    }

    /// How the open diagram draws its connectors, its grid, and where it is linked from.
    fn diagram_settings(&mut self, ui: &mut egui::Ui) {
        let idx = self.current;
        field_label(ui, "Connectors");
        let mut style = self.project.diagrams[idx].connectors;
        egui::ComboBox::from_id_salt(("connectors", idx)).selected_text(style.label()).width(ui.available_width()).icon(chevron).show_ui(ui, |ui| {
            for s in model::ConnectorStyle::ALL {
                ui.selectable_value(&mut style, s, s.label());
            }
        });
        if style != self.project.diagrams[idx].connectors {
            self.checkpoint();
            self.project.diagrams[idx].connectors = style;
        }
        ui.add_space(10.0);
        check(ui, &mut self.show_grid, "Show grid");
        check(ui, &mut self.snap, "Snap to grid");
        self.diagram_links(ui);
    }

    /// Where this diagram can be reached from: back to the diagram it was opened from, and the
    /// shapes in other diagrams that open it.
    fn diagram_links(&mut self, ui: &mut egui::Ui) {
        let Some(here) = self.diagram().map(|d| d.id) else { return };
        let back = self.back.last().and_then(|&id| self.project.diagrams.iter().find(|d| d.id == id)).map(|d| d.name.clone());
        let from: Vec<(u64, String, String)> = self
            .project
            .diagrams
            .iter()
            .flat_map(|d| d.nodes.iter().filter(|n| n.link == Some(here) && d.id != here).map(move |n| (d.id, d.name.clone(), n.name.clone())))
            .collect();
        if back.is_none() && from.is_empty() {
            return;
        }
        ui.add_space(14.0);
        section(ui, "Linked diagrams");
        ui.add_space(4.0);
        if let Some(name) = back {
            if ui.button(format!("Back to {name}")).on_hover_text(self.keys.text(Action::Back)).clicked() {
                self.go_back();
            }
        }
        if !from.is_empty() {
            field_label(ui, "Opened from");
            for (diagram, dname, shape) in from {
                let label = if shape.is_empty() { dname } else { format!("{shape} in {dname}") };
                if ui.link(label).clicked() {
                    self.go_to_diagram(diagram);
                }
            }
        }
    }

    /// Show the diagram with this id. False when there is none.
    fn go_to_diagram(&mut self, id: u64) -> bool {
        let Some(i) = self.project.diagrams.iter().position(|d| d.id == id) else { return false };
        if i != self.current {
            self.current = i;
            self.sel.clear();
            self.tool = Tool::Select;
        }
        true
    }

    /// Open the diagram a shape links to, remembering where we came from for Back.
    fn follow_link(&mut self, target: u64) {
        let here = self.diagram().map(|d| d.id);
        if self.go_to_diagram(target) {
            if let Some(h) = here.filter(|&h| h != target) {
                self.back.push(h);
            }
        } else {
            self.status = "The linked diagram no longer exists".into();
        }
    }

    /// Return to the diagram the last link was followed from.
    fn go_back(&mut self) {
        while let Some(id) = self.back.pop() {
            if self.go_to_diagram(id) {
                return;
            }
        }
    }

    /// Every shape that can be matched across diagrams, by kind of element and name: any
    /// package-like element counts as a package, names ignore case and surrounding spaces.
    fn shape_index(&self) -> HashMap<(String, String), Vec<(u64, u64)>> {
        let mut index: HashMap<_, Vec<_>> = HashMap::new();
        for d in &self.project.diagrams {
            for n in &d.nodes {
                if let Some(k) = match_key(n) {
                    index.entry(k).or_default().push((d.id, n.id));
                }
            }
        }
        index
    }

    /// The same shape in other diagrams, so a package in a package diagram finds the package of
    /// that name in a class diagram.
    fn appearances(&self, node: &Node, index: &HashMap<(String, String), Vec<(u64, u64)>>) -> Vec<(u64, u64)> {
        let here = self.diagram().map(|d| d.id);
        let mut seen: Vec<(u64, u64)> = match_key(node).and_then(|k| index.get(&k)).map_or(vec![], |v| v.iter().copied().filter(|(d, _)| Some(*d) != here).collect());
        // Sorted by diagram name ignoring case, as the reference app lists a shape's other views.
        let name = |id: u64| self.project.diagrams.iter().find(|d| d.id == id).map(|d| d.name.to_lowercase()).unwrap_or_default();
        seen.sort_by_cached_key(|&(d, _)| name(d));
        seen
    }

    /// Where clicking a shape's badge takes you: the diagram it opens (at the same shape there, if
    /// it has one), or else the first other diagram that shows the same shape.
    fn shape_target(&self, node: &Node, index: &HashMap<(String, String), Vec<(u64, u64)>>) -> Option<(u64, Option<u64>)> {
        let seen = self.appearances(node, index);
        match node.link.filter(|t| self.project.diagrams.iter().any(|d| d.id == *t)) {
            Some(t) => Some((t, seen.iter().find(|(d, _)| *d == t).map(|(_, n)| *n))),
            None => seen.first().map(|&(d, n)| (d, Some(n))),
        }
    }

    /// Follow a shape to where it leads. False when it leads nowhere.
    fn open_shape(&mut self, node: u64) -> bool {
        let index = self.shape_index();
        let Some(target) = self.diagram().and_then(|d| d.node(node)).and_then(|n| self.shape_target(n, &index)) else { return false };
        self.follow_to(target.0, target.1);
        true
    }

    /// Open a diagram and, when given, select that shape and centre the view on it.
    fn follow_to(&mut self, diagram: u64, shape: Option<u64>) {
        self.follow_link(diagram);
        let Some(r) = shape.and_then(|id| self.diagram().filter(|d| d.id == diagram).and_then(|d| d.node(id))).map(|n| n.rect()) else { return };
        self.sel = vec![shape.unwrap()];
        self.pulse = shape.map(|id| (id, None));
        let zoom = self.views.get(&diagram).map_or(1.0, |v| v.1);
        let avail = self.canvas_rect.size();
        self.glide_to(avail / 2.0 - r.center().to_vec2() * zoom, zoom, GLIDE_SECS);
    }

    /// Make a new diagram for a shape to open (a package gets a class diagram, a use case an
    /// activity diagram...), named after the shape, link it and open it.
    fn new_linked_diagram(&mut self, node: u64) {
        let Some(n) = self.diagram().and_then(|d| d.node(node)).cloned() else { return };
        let here = self.diagram().map(|d| d.kind.clone()).unwrap_or_default();
        let kind = model::linked_kind(&n.elem, &here);
        self.checkpoint();
        let id = self.project.new_id();
        let name = if n.name.trim().is_empty() { kind.clone() } else { n.name.trim().to_string() };
        self.project.diagrams.push(Diagram { connectors: self.new_connectors, ..Diagram::new(id, name, kind) });
        self.update_node(node, |n| n.link = Some(id));
        self.follow_link(id);
    }

    /// The diagram a shape opens: pick one, open it, or make a new one for it.
    fn node_link(&mut self, ui: &mut egui::Ui, node: &Node) {
        field_label(ui, "Opens diagram");
        let here = self.diagram().map(|d| d.id);
        let target = node.link.and_then(|id| self.project.diagrams.iter().find(|d| d.id == id));
        let mut link = target.map(|d| d.id);
        let shown = target.map_or("Nothing".to_string(), |d| d.name.clone());
        egui::ComboBox::from_id_salt(("link", node.id)).selected_text(shown).width(ui.available_width()).icon(chevron).show_ui(ui, |ui| {
            ui.selectable_value(&mut link, None, "Nothing");
            for d in self.project.diagrams.iter().filter(|d| Some(d.id) != here) {
                ui.selectable_value(&mut link, Some(d.id), &d.name).on_hover_text(&d.kind);
            }
        });
        if link != target.map(|d| d.id) {
            self.checkpoint();
            self.update_node(node.id, |n| n.link = link);
        }
        ui.horizontal(|ui| match link {
            Some(t) => {
                if ui.button("Open").clicked() {
                    self.follow_link(t);
                }
            }
            None => {
                let kind = model::linked_kind(&node.elem, &self.diagram().map(|d| d.kind.clone()).unwrap_or_default());
                if ui.button(format!("New {kind}")).on_hover_text("Make a diagram for this shape and open it").clicked() {
                    self.new_linked_diagram(node.id);
                }
            }
        });
        let seen = self.appearances(node, &self.shape_index());
        if !seen.is_empty() {
            ui.add_space(6.0);
            field_label(ui, "Also in");
            for (d, n) in seen {
                let Some(name) = self.project.diagrams.iter().find(|x| x.id == d).map(|x| x.name.clone()) else { continue };
                if ui.link(name).on_hover_text("Open that diagram at this shape").clicked() {
                    self.follow_to(d, Some(n));
                }
            }
        }
    }

    /// The small diagram badge on shapes that open another diagram; clicking it opens that diagram.
    /// True while the pointer is over a badge, so the canvas leaves the click alone.
    fn link_badges(&mut self, ui: &mut egui::Ui, painter: &egui::Painter) -> bool {
        let Some(d) = self.diagram() else { return false };
        let view = self.view();
        let names: HashMap<u64, &str> = self.project.diagrams.iter().map(|d| (d.id, d.name.as_str())).collect();
        let mut open = None;
        let mut over = false;
        let index = self.shape_index();
        for n in &d.nodes {
            let Some(target) = self.shape_target(n, &index) else { continue };
            let r = view.rect_to_screen(Rect::from_min_size(pos2(n.rect[0], n.rect[1]), vec2(n.rect[2], n.rect[3])));
            let size = LINK_BADGE.min(r.width() * 0.5).min(r.height() * 0.5);
            let badge = Rect::from_min_size(r.right_bottom() - vec2(size + 3.0, size + 3.0), vec2(size, size));
            let resp = ui.interact(badge, egui::Id::unique(("link-badge", n.id)), Sense::click()).on_hover_text(format!("Open “{}” (Ctrl+click the shape)", names[&target.0])).on_hover_cursor(egui::CursorIcon::PointingHand);
            over |= resp.hovered();
            let fill = if resp.hovered() { accent() } else { accent().gamma_multiply(0.85) };
            painter.rect_filled(badge, 3.0, fill);
            // A tiny diagram: two boxes joined by a line.
            let s = badge.width() / 16.0;
            let at = |x: f32, y: f32| badge.min + vec2(x * s, y * s);
            let ink = Stroke::new(1.2 * s.max(0.8), Color32::WHITE);
            painter.rect_stroke(Rect::from_min_max(at(3.0, 3.0), at(8.0, 7.0)), 0.0, ink, egui::StrokeKind::Middle);
            painter.rect_stroke(Rect::from_min_max(at(8.0, 9.0), at(13.0, 13.0)), 0.0, ink, egui::StrokeKind::Middle);
            painter.line_segment([at(5.5, 7.0), at(5.5, 11.0)], ink);
            painter.line_segment([at(5.5, 11.0), at(8.0, 11.0)], ink);
            if resp.clicked() {
                open = Some(target);
            }
        }
        if let Some((d, n)) = open {
            self.follow_to(d, n);
        }
        over
    }

    /// Applies a text edit, remembering the project once per editing session for undo.
    fn text_changed(&mut self, r: egui::Response, apply: impl FnOnce(&mut Self)) {
        if r.gained_focus() {
            self.checkpoint();
        }
        if r.changed() {
            apply(self);
        }
    }

    fn update_node(&mut self, id: u64, f: impl FnOnce(&mut Node)) {
        if let Some(n) = self.diagram_mut().and_then(|d| d.node_mut(id)) {
            f(n);
        }
    }

    fn update_edge(&mut self, id: u64, f: impl FnOnce(&mut Edge)) {
        if let Some(e) = self.diagram_mut().and_then(|d| d.edge_mut(id)) {
            f(e);
        }
    }

    /// Hovering a shape that has details or a description shows them by the pointer.
    fn details_tooltip(&self, resp: &egui::Response) {
        if !matches!(self.drag, Drag::None) || self.editing.is_some() {
            return;
        }
        let Some(p) = resp.hover_pos() else { return };
        let Hit::Node(id) = self.hit(self.view().to_diagram(p)) else { return };
        let Some(n) = self.diagram().and_then(|d| d.node(id)) else { return };
        let filled: Vec<&(String, String)> = n.props.iter().filter(|(_, v)| !v.trim().is_empty()).collect();
        if filled.is_empty() && n.doc.trim().is_empty() {
            return;
        }
        resp.clone().on_hover_ui_at_pointer(|ui| {
            ui.label(RichText::new(&n.name).strong());
            if !n.doc.trim().is_empty() {
                ui.label(&n.doc);
            }
            egui::Grid::new("detail_tip").num_columns(2).show(ui, |ui| {
                for (k, v) in filled {
                    ui.label(RichText::new(k).weak());
                    ui.label(v);
                    ui.end_row();
                }
            });
        });
    }

    /// Named details: a use case always offers the reference set (ID, level, status,
    /// preconditions...); any shape shows the details it was opened with and can get more.
    fn node_details(&mut self, ui: &mut egui::Ui, node: &Node) {
        let id = node.id;
        use model::DetailKind;
        let template: &[(&str, DetailKind)] = if node.elem == "UseCase" { model::USE_CASE_DETAILS } else { &[] };
        let mut keys: Vec<String> = template.iter().map(|(k, _)| k.to_string()).collect();
        for (k, _) in &node.props {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        egui::CollapsingHeader::new(RichText::new("Details").size(13.0)).id_salt(("details", id)).default_open(true).show(ui, |ui| {
            for key in &keys {
                field_label(ui, key);
                let current = node.prop(key).to_string();
                let kind = template.iter().find(|(k, _)| k == key).map(|(_, kind)| kind);
                let k = key.clone();
                if let Some(DetailKind::Choice(options)) = kind {
                    let mut chosen = current.clone();
                    egui::ComboBox::from_id_salt(("detail", id, key.as_str())).selected_text(if chosen.is_empty() { "—" } else { chosen.as_str() }).width(ui.available_width()).icon(chevron).show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen, String::new(), "—");
                        for o in options.iter() {
                            ui.selectable_value(&mut chosen, o.to_string(), *o);
                        }
                        // A value the list doesn't have (from another tool) stays choosable.
                        if !current.is_empty() && !options.contains(&current.as_str()) {
                            ui.selectable_value(&mut chosen, current.clone(), current.as_str());
                        }
                    });
                    if chosen != current {
                        self.checkpoint();
                        self.update_node(id, |n| n.set_prop(&k, chosen));
                    }
                    continue;
                }
                let mut v = current;
                let long = matches!(kind, Some(DetailKind::Lines)) || v.contains('\n');
                let edit = if long { egui::TextEdit::multiline(&mut v).desired_rows(2) } else { egui::TextEdit::singleline(&mut v) };
                let r = ui.add(edit.desired_width(f32::INFINITY).margin(FIELD_MARGIN).id_salt(("detail", id, key.as_str())));
                self.text_changed(r, |app| app.update_node(id, |n| n.set_prop(&k, v)));
            }
            // Button first, right to left, so the box only takes the room left over (a fixed guess
            // made the row overflow, and the panel grew by a little every frame).
            ui.add_space(6.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let key = self.new_detail.trim().to_string();
                let add = ui.add_enabled(!key.is_empty(), egui::Button::new("Add")).clicked();
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_detail).hint_text("New detail name").margin(FIELD_MARGIN).desired_width(ui.available_width()));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let key = self.new_detail.trim().to_string();
                if (add || enter) && !key.is_empty() && !keys.contains(&key) {
                    self.checkpoint();
                    self.update_node(id, |n| n.props.push((key, "…".into())));
                    self.new_detail.clear();
                }
            });
        });
        ui.add_space(6.0);
    }

    fn node_properties(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(node) = self.diagram().and_then(|d| d.node(id)).cloned() else { return };
        let spec = self.cat.spec(&node.elem);
        props_header(ui, &spec.label, 1);
        field_label(ui, "Name");
        let mut name = node.name.clone();
        let r = ui.add(field(&mut name));
        self.text_changed(r, |app| app.update_node(id, |n| n.name = name));
        field_label(ui, "Stereotype");
        let mut st = node.stereotype.clone();
        let hint = spec.keyword.clone().unwrap_or_else(|| "e.g. entity".into());
        let r = ui.add(field(&mut st).hint_text(hint));
        self.text_changed(r, |app| app.update_node(id, |n| n.stereotype = st));
        let classifier = spec.shape() == Shape::Classifier;
        field_label(ui, if classifier { "Compartments (a line with -- starts the next one)" } else { "Text" });
        let mut body = node.body.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut body).code_editor().margin(FIELD_MARGIN).desired_rows(if classifier { 6 } else { 3 }).desired_width(f32::INFINITY));
        let body_spec = spec.clone();
        let grid = self.grid;
        self.text_changed(r, |app| {
            app.update_node(id, |n| {
                n.body = body;
                let min = render::min_height(n, &body_spec);
                if n.rect[3] < min {
                    n.rect[3] = model::snap(min + 5.0, grid).max(min);
                }
            })
        });
        field_label(ui, "Description");
        let mut doc = node.doc.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut doc).margin(FIELD_MARGIN).desired_rows(3).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.update_node(id, |n| n.doc = doc));
        self.node_link(ui, &node);
        ui.add_space(8.0);
        self.node_details(ui, &node);
        field_label(ui, "Fill");
        ui.horizontal(|ui| {
            let mut c = render::node_fill(&node, &spec);
            let r = egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::OnlyBlend);
            if r.clicked() {
                self.checkpoint();
            }
            if r.changed() {
                let v = c.to_srgba_unmultiplied();
                self.update_node(id, |n| n.fill = Some(v));
            }
            if node.fill.is_some() && ui.small_button("Reset").clicked() {
                self.checkpoint();
                self.update_node(id, |n| n.fill = None);
            }
        });
        field_label(ui, "Position and size");
        let mut r = node.rect;
        let mut changed = false;
        let mut started = false;
        egui::Grid::new("geom").num_columns(4).show(ui, |ui| {
            for (i, label) in ["X", "Y", "W", "H"].iter().enumerate() {
                ui.label(RichText::new(*label).size(12.0).weak());
                let range = if i >= 2 { 6.0..=5000.0 } else { -100000.0..=100000.0 };
                let resp = ui.add(egui::DragValue::new(&mut r[i]).speed(1.0).range(range));
                changed |= resp.changed();
                started |= resp.drag_started() || resp.gained_focus();
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if started {
            self.checkpoint();
        }
        if changed {
            self.update_node(id, |n| n.rect = r);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("Bring to front").clicked() {
                self.reorder(true);
            }
            if ui.button("Send to back").clicked() {
                self.reorder(false);
            }
        });
        if ui.button("Delete").clicked() {
            self.delete_selection();
        }
    }

    fn edge_properties(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(edge) = self.diagram().and_then(|d| d.edge(id)).cloned() else { return };
        let spec = self.cat.spec(&edge.elem);
        props_header(ui, &spec.label, 1);
        field_label(ui, "Name");
        let mut name = edge.name.clone();
        let r = ui.add(field(&mut name));
        self.text_changed(r, |app| app.update_edge(id, |e| e.name = name));
        field_label(ui, "Type");
        let kind = self.diagram().map(|d| d.kind.clone()).unwrap_or_default();
        let mut choices: Vec<String> = self.cat.diagram(&kind).map(|d| d.elements.iter().filter(|e| self.cat.spec(e).is_edge()).cloned().collect()).unwrap_or_default();
        if !choices.contains(&edge.elem) {
            choices.insert(0, edge.elem.clone());
        }
        let mut chosen = edge.elem.clone();
        // A message offers the reference message types, under its names.
        let message = interop::MESSAGE_TYPES.iter().find(|(_, t, _)| *t == edge.elem);
        let shown = message.map_or(spec.label.clone(), |(label, _, _)| label.to_string());
        egui::ComboBox::from_id_salt(("edge-type", id)).selected_text(shown).width(ui.available_width()).icon(chevron).show_ui(ui, |ui| {
            if message.is_some() {
                for (label, tool, _) in interop::MESSAGE_TYPES {
                    ui.selectable_value(&mut chosen, tool.to_string(), label);
                }
            } else {
                for c in &choices {
                    ui.selectable_value(&mut chosen, c.clone(), self.cat.spec(c).label);
                }
            }
        });
        if chosen != edge.elem {
            self.checkpoint();
            self.update_edge(id, |e| e.elem = chosen);
        }
        // The shapes it joins, side by side.
        let end_name = |n: u64| self.diagram().and_then(|d| d.node(n)).map(|n| if n.name.trim().is_empty() { self.cat.spec(&n.elem).label } else { n.name.clone() }).unwrap_or_default();
        let (from, to) = (end_name(edge.from), end_name(edge.to));
        ui.add_space(6.0);
        ui.columns(2, |cols| {
            for (col, (label, name)) in cols.iter_mut().zip([("From", from), ("To", to)]) {
                col.spacing_mut().item_spacing.y = 4.0;
                col.label(RichText::new(label).size(12.0).weak());
                read_only(col, &name);
            }
        });
        for (label, slot) in [("Source end (role / multiplicity)", 1), ("Target end (role / multiplicity)", 2)] {
            field_label(ui, label);
            let mut v = if slot == 1 { edge.from_label.clone() } else { edge.to_label.clone() };
            let r = ui.add(field(&mut v));
            self.text_changed(r, |app| app.update_edge(id, |e| if slot == 1 { e.from_label = v } else { e.to_label = v }));
        }
        field_label(ui, "Description");
        let mut doc = edge.doc.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut doc).margin(FIELD_MARGIN).desired_rows(3).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.update_edge(id, |e| e.doc = doc));
        // Like the reference per-connector menu: "Follow Diagram" first, then the five styles.
        field_label(ui, "Style");
        let current = self.diagram().and_then(|d| d.edge(id)).and_then(|e| e.style);
        let mut style = current;
        let name = |s: Option<model::ConnectorStyle>| s.map_or("Follow Diagram", |s| s.label());
        egui::ComboBox::from_id_salt(("edge-style", id)).selected_text(name(style)).width(ui.available_width()).icon(chevron).show_ui(ui, |ui| {
            ui.selectable_value(&mut style, None, name(None));
            for s in model::ConnectorStyle::ALL {
                ui.selectable_value(&mut style, Some(s), s.label());
            }
        });
        if style != current {
            self.checkpoint();
            self.update_edge(id, |e| e.style = style);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("Reverse direction").clicked() {
                self.checkpoint();
                self.update_edge(id, |e| {
                    std::mem::swap(&mut e.from, &mut e.to);
                    std::mem::swap(&mut e.from_label, &mut e.to_label);
                });
            }
            if ui.button("Delete").clicked() {
                self.delete_selection();
            }
        });
    }

    // ----- canvas ---------------------------------------------------------

    /// The canvas takes input in the free middle; it paints over `board`, which reaches under the cards.
    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        self.canvas_rect = resp.rect;
        let rect = resp.rect;
        let Some(id) = self.diagram().map(|d| d.id) else {
            painter.text(rect.center(), Align2::CENTER_CENTER, "Create a diagram with +", FontId::proportional(18.0), Color32::GRAY);
            return;
        };
        let resized = matches!(self.auto_fit, Some((d, size)) if d == id && size != rect.size());
        if !self.views.contains_key(&id) || resized {
            self.fit_view();
            self.auto_fit = Some((id, rect.size()));
            if let Some(zoom) = self.start_zoom {
                self.zoom_to(zoom, None);
                self.auto_fit = Some((id, rect.size()));
            }
        }
        self.step_glide(ui.ctx());

        // Zoom and pan with the wheel or trackpad.
        let pinched = self.pinch.as_ref().map_or(1.0, |p| p.take());
        if resp.hovered() {
            // Pinch and Ctrl + scroll arrive as zoom; on Linux Wayland pinches come from our own
            // listener (see pinch.rs). "Scroll zooms" turns two-finger up/down scrolling into zoom
            // for touchpads that can't pinch.
            let (scroll, zoom_delta, hover, shift) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos(), i.modifiers.shift));
            // A mouse wheel's Ctrl + notch zooms by the reference flat step around the pointer
            //.
            let notches: f32 = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, .. } if modifiers.command && delta.y != 0.0 => Some(delta.y.signum()),
                        _ => None,
                    })
                    .sum()
            });
            let zoom_delta = if notches != 0.0 { pinched } else { zoom_delta * pinched };
            if notches != 0.0 {
                let (_, zoom) = self.view_state();
                self.zoom_to(zoom + notches * ZOOM_STEP, hover);
            }
            if zoom_delta != 1.0 {
                self.zoom_by(zoom_delta, hover);
            } else if self.scroll_zooms && !shift && scroll.y != 0.0 {
                self.zoom_by((scroll.y / 250.0).exp(), hover);
                if scroll.x != 0.0 {
                    let (pan, zoom) = self.view_state();
                    self.set_view_state(pan + vec2(scroll.x, 0.0), zoom);
                }
            } else if scroll != Vec2::ZERO {
                let (pan, zoom) = self.view_state();
                self.set_view_state(pan + scroll, zoom);
            }
        }

        // The board ends where the docked bars begin: no grid or diagram shows behind them.
        let painter = painter.with_clip_rect(rect);
        let pal = self.palette();
        self.paint_grid(&painter, rect);
        let items = render::diagram_items(self.diagram().unwrap(), &self.cat, &pal);
        render::paint(&painter, &items, &self.view());

        let on_badge = !self.hide_selection && self.link_badges(ui, &painter);
        let on_minimap = self.minimap_input(ui);
        if !on_badge && !on_minimap {
            self.canvas_input(ui, &resp);
        }
        if !self.hide_selection {
            self.paint_pulse(ui, &painter);
            self.paint_overlay(ui, &painter, &resp);
            crate::guides::paint(&painter, &self.view(), &self.guides);
            if let Some(d) = self.diagram() {
                self.minimap.paint(&painter, rect, &self.view(), d, &self.cat, self.dark);
            }
        }
        self.inline_editor(ui);
        self.details_tooltip(&resp);
        resp.context_menu(|ui| self.context_menu(ui));
        if !self.hide_selection {
            self.toast(ui, rect);
        }
    }

    /// The latest message, as a dark toast in the canvas corner. It goes when dismissed, and by
    /// itself after a few seconds.
    fn toast(&mut self, ui: &mut egui::Ui, canvas: Rect) {
        if self.status.is_empty() || self.screenshot_path.is_some() {
            return;
        }
        let age = (ui.input(|i| i.time) - self.toast_at) as f32;
        let left = TOAST_SECS - age;
        if left <= 0.0 {
            self.status.clear();
            self.toast.clear();
            return;
        }
        // It fades in, and the last half second fades out; both in a straight line.
        let fade = if self.motion() { (age / FADE_SECS).min(left / 0.5).min(1.0) } else { 1.0 };
        if fade < 1.0 {
            ui.ctx().request_repaint();
        } else {
            let still = if self.motion() { left - 0.5 } else { left };
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(still));
        }
        let dark = self.dark;
        let mut dismiss = false;
        egui::Area::new(egui::Id::unique("toast")).fade_in(false).pivot(Align2::LEFT_BOTTOM).fixed_pos(canvas.left_bottom() + vec2(14.0, -14.0)).show(ui.ctx(), |ui| {
            ui.set_opacity(fade);
            let (fill, chip, words) = theme::toast(dark);
            egui::Frame::new().fill(fill).corner_radius(8).inner_margin(egui::Margin { left: 14, right: 8, top: 7, bottom: 7 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.scope(|ui| {
                        ui.set_max_width((canvas.width() - 150.0).clamp(80.0, 560.0));
                        ui.add(egui::Label::new(RichText::new(&self.status).size(13.5).color(words)).truncate());
                    });
                    dismiss = ui.add(egui::Button::new(RichText::new("Dismiss").size(13.0).color(words)).fill(chip).stroke(Stroke::NONE)).clicked();
                });
            });
        });
        if dismiss {
            self.status.clear();
            self.toast.clear();
        }
    }

    /// A brief highlight on the shape a search result or a link led to: once the view has
    /// arrived, two rings in the accent grow out of its outline and fade, so the eye lands on it.
    /// With "Reduce motion" it is a still outline for as long. Never in a picture.
    fn paint_pulse(&mut self, ui: &egui::Ui, painter: &egui::Painter) {
        let Some((id, started)) = self.pulse else { return };
        if self.glide.is_some() {
            return;
        }
        let now = ui.input(|i| i.time);
        let start = started.unwrap_or(now);
        let t = (now - start) as f32 / PULSE_SECS;
        let rect = self.diagram().and_then(|d| d.node(id)).map(|n| self.view().rect_to_screen(n.rect()));
        let (Some(rect), true) = (rect, t < 1.0 && self.screenshot_path.is_none()) else {
            self.pulse = None;
            return;
        };
        self.pulse = Some((id, Some(start)));
        if !self.motion() {
            painter.rect_stroke(rect.expand(3.0), CornerRadius::same(4), Stroke::new(2.0, accent()), StrokeKind::Outside);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32((1.0 - t) * PULSE_SECS));
            return;
        }
        for delay in [0.0, 0.25] {
            let u = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
            let grown = ease_out_cubic(u);
            let stroke = Stroke::new(2.5 * (1.0 - u) + 0.5, accent().gamma_multiply((1.0 - u) * 0.9));
            painter.rect_stroke(rect.expand(3.0 + 18.0 * grown), CornerRadius::same(4), stroke, StrokeKind::Outside);
        }
        ui.ctx().request_repaint();
    }

    /// Select the shape with this name in the open diagram (for screenshots: `--select NAME`).
    pub fn select_named(&mut self, name: &str) -> bool {
        let found = self.diagram().and_then(|d| d.nodes.iter().find(|n| n.name == name)).map(|n| n.id);
        self.sel = found.into_iter().collect();
        found.is_some()
    }

    /// The minimap's clicks and drags; true while the pointer is on it.
    fn minimap_input(&mut self, ui: &egui::Ui) -> bool {
        let bounds = self.diagram().and_then(|d| d.bounds()).filter(|_| self.show_minimap && !self.hide_selection && matches!(self.drag, Drag::None));
        let out = self.minimap.interact(ui, self.canvas_rect, chrome::MINIMAP_LIFT, &self.view(), bounds);
        if let Some(centre) = out.centre {
            let (_, zoom) = self.view_state();
            let pan = crate::minimap::pan_to(centre, self.canvas_rect.size(), zoom);
            // A press away from the frame glides there; dragging the frame follows the hand, and
            // holding still after the press lets the glide finish.
            let on_its_way = self.glide.as_ref().is_some_and(|g| (g.to.0 - pan).length() < 0.5);
            if out.jump {
                self.glide_to(pan, zoom, GLIDE_SECS);
            } else if !on_its_way {
                self.set_view_state(pan, zoom);
            }
        }
        out.over
    }

    /// The shapes on screen that a drag can line up with: all but those being dragged.
    fn guide_others(&self, moving: &[u64]) -> Vec<Rect> {
        let seen = crate::minimap::visible(self.canvas_rect, &self.view());
        let Some(d) = self.diagram() else { return vec![] };
        d.nodes.iter().filter(|n| !moving.contains(&n.id)).map(|n| n.rect()).filter(|r| r.intersects(seen)).collect()
    }

    /// Whether a drag catches on guides now, and how near (diagram units) it has to come.
    fn guide_reach(&self, ui: &egui::Ui) -> Option<f32> {
        (self.align_guides && !ui.input(|i| i.modifiers.alt)).then(|| crate::guides::THRESHOLD_PX / self.view().zoom)
    }

    fn paint_grid(&self, painter: &egui::Painter, rect: Rect) {
        if !self.show_grid || self.hide_selection {
            return;
        }
        let view = self.view();
        let mut step = self.grid * view.zoom;
        while step < 12.0 {
            step *= 2.0;
        }
        let col = theme::grid_dot(self.dark);
        let o = view.origin + view.pan;
        let x0 = rect.left() + (o.x - rect.left()).rem_euclid(step);
        let y0 = rect.top() + (o.y - rect.top()).rem_euclid(step);
        let mut x = x0;
        while x < rect.right() {
            let mut y = y0;
            while y < rect.bottom() {
                // A tiny square reads as a dot and costs far less to draw than a circle.
                painter.rect_filled(Rect::from_center_size(pos2(x, y), vec2(2.0, 2.0)), 0.0, col);
                y += step;
            }
            x += step;
        }
    }

    fn canvas_input(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        let view = self.view();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let dpos = pointer.map(|p| view.to_diagram(p));
        let (shift, middle, space) = ui.input(|i| (i.modifiers.shift, i.pointer.button_down(PointerButton::Middle), i.key_down(Key::Space)));

        if resp.secondary_clicked() {
            if let Some(p) = dpos {
                self.context_hit = self.hit(p);
                match self.context_hit {
                    Hit::Node(id) | Hit::Edge(id) | Hit::Label(id, _) if !self.sel.contains(&id) => self.sel = vec![id],
                    _ => {}
                }
            }
        }

        if !resp.dragged() {
            self.guides = Default::default();
        }
        if resp.drag_started() {
            let Some(p) = dpos else { return };
            if middle || space || resp.dragged_by(PointerButton::Secondary) {
                self.drag = Drag::Pan;
            } else {
                match (self.tool.clone(), self.hit(p)) {
                    (Tool::Connect(elem), Hit::Node(id) | Hit::Connector(id)) => {
                        self.drag = Drag::Connect { from: id, elem };
                    }
                    (Tool::Select, Hit::Connector(id)) => {
                        if let Some(elem) = self.default_connector() {
                            self.drag = Drag::Connect { from: id, elem };
                        }
                    }
                    (Tool::Select, Hit::Handle(id, h)) => {
                        let orig = self.diagram().and_then(|d| d.node(id)).map(|n| n.rect()).unwrap_or(Rect::NOTHING);
                        self.checkpoint();
                        self.drag = Drag::Resize { id, handle: h, orig };
                    }
                    (Tool::Select, Hit::Node(id)) => {
                        if !self.sel.contains(&id) {
                            if shift {
                                self.sel.push(id)
                            } else {
                                self.sel = vec![id]
                            }
                        }
                        let orig = self.moving_set();
                        self.checkpoint();
                        self.drag = Drag::Move { start: p, orig };
                    }
                    (Tool::Select, Hit::Edge(id)) => self.sel = vec![id],
                    (Tool::Select, Hit::End(edge, end)) => self.drag = Drag::End { edge, end },
                    (Tool::Select, Hit::Label(edge, slot)) => {
                        self.sel = vec![edge];
                        let orig = self.diagram().and_then(|d| d.edge(edge)).map(|e| e.label_offsets[slot]).unwrap_or_default();
                        self.checkpoint();
                        self.drag = Drag::Label { edge, slot, start: p, orig };
                    }
                    (Tool::Select, Hit::None) => {
                        if !shift {
                            self.sel.clear();
                        }
                        self.drag = Drag::Marquee { start: p };
                    }
                    _ => {}
                }
            }
        }

        if resp.dragged() {
            let delta = resp.drag_delta();
            match &self.drag {
                Drag::Pan => {
                    let (pan, zoom) = self.view_state();
                    self.set_view_state(pan + delta, zoom);
                }
                Drag::Move { start, orig } => {
                    if let Some(p) = dpos {
                        let mut off = p - *start;
                        let orig = orig.clone();
                        // Guides come first; an axis with nothing to catch on keeps to the grid.
                        let ids: Vec<u64> = orig.iter().map(|(id, _)| *id).collect();
                        let bounds = orig.iter().map(|(_, r)| Rect::from_min_size(pos2(r[0], r[1]), vec2(r[2], r[3]))).reduce(|a, b| a.union(b));
                        let reach = self.guide_reach(ui).zip(bounds);
                        let others = if reach.is_some() { self.guide_others(&ids) } else { vec![] };
                        let caught = reach.map_or([None, None], |(reach, b)| crate::guides::snap_move(b.translate(off), &others, reach));
                        if let Some((_, r)) = orig.first() {
                            for (axis, caught) in caught.into_iter().enumerate() {
                                match caught {
                                    Some(d) => off[axis] += d,
                                    None if self.snap => off[axis] = model::snap(r[axis] + off[axis], self.grid) - r[axis],
                                    None => {}
                                }
                            }
                        }
                        self.guides = reach.map(|(_, b)| crate::guides::marks(b.translate(off), &others, None)).unwrap_or_default();
                        if let Some(d) = self.diagram_mut() {
                            for (id, r) in orig {
                                if let Some(n) = d.node_mut(id) {
                                    n.rect = [r[0] + off.x, r[1] + off.y, r[2], r[3]];
                                }
                            }
                        }
                    }
                }
                Drag::Resize { id, handle, orig } => {
                    if let Some(p) = dpos {
                        let (id, handle, orig) = (*id, *handle, *orig);
                        // The edges this handle moves: left, right, top, bottom.
                        let edges = [[0, 3, 5].contains(&handle), [2, 4, 7].contains(&handle), [0, 1, 2].contains(&handle), [5, 6, 7].contains(&handle)];
                        let stretch = |p: Pos2| {
                            let mut r = orig;
                            if edges[0] {
                                r.min.x = p.x.min(r.max.x - 6.0);
                            }
                            if edges[1] {
                                r.max.x = p.x.max(r.min.x + 6.0);
                            }
                            if edges[2] {
                                r.min.y = p.y.min(r.max.y - 6.0);
                            }
                            if edges[3] {
                                r.max.y = p.y.max(r.min.y + 6.0);
                            }
                            r
                        };
                        // As when moving: guides first, then the grid.
                        let reach = self.guide_reach(ui);
                        let others = if reach.is_some() { self.guide_others(&[id]) } else { vec![] };
                        let caught = reach.map_or([None, None], |reach| crate::guides::snap_resize(stretch(p), edges, &others, reach));
                        let mut p = p;
                        for (axis, caught) in caught.into_iter().enumerate() {
                            match caught {
                                Some(d) => p[axis] += d,
                                None if self.snap => p[axis] = model::snap_pos(p, self.grid)[axis],
                                None => {}
                            }
                        }
                        let r = stretch(p);
                        self.guides = reach.map(|_| crate::guides::marks(r, &others, Some(edges))).unwrap_or_default();
                        self.update_node(id, |n| n.set_rect(r));
                    }
                }
                Drag::Label { edge, slot, start, orig } => {
                    if let Some(p) = dpos {
                        let (edge, slot, off) = (*edge, *slot, p - *start);
                        let moved = [orig[0] + off.x, orig[1] + off.y];
                        if let Some(e) = self.diagram_mut().and_then(|d| d.edge_mut(edge)) {
                            e.label_offsets[slot] = moved;
                        }
                    }
                }
                _ => {}
            }
        }

        if resp.drag_stopped() {
            match std::mem::replace(&mut self.drag, Drag::None) {
                Drag::Marquee { start } => {
                    if let (Some(p), Some(d)) = (dpos, self.diagram()) {
                        let area = Rect::from_two_pos(start, p);
                        let mut hits: Vec<u64> = d.nodes.iter().filter(|n| area.contains_rect(n.rect())).map(|n| n.id).collect();
                        let edges: Vec<u64> = d.edges.iter().filter(|e| hits.contains(&e.from) && hits.contains(&e.to)).map(|e| e.id).collect();
                        hits.extend(edges);
                        for h in hits {
                            if !self.sel.contains(&h) {
                                self.sel.push(h);
                            }
                        }
                    }
                }
                Drag::Connect { from, elem } => {
                    match dpos.and_then(|p| self.drop_target(p)) {
                        Some(to) => self.add_edge(&elem, from, to),
                        None => self.status = "Drop the connector on a shape to connect".into(),
                    }
                    if !shift {
                        self.tool = Tool::Select;
                    }
                }
                Drag::Move { orig, .. } => {
                    // A press that didn't move anything shouldn't cost an undo step.
                    let unchanged = self.diagram().is_some_and(|d| orig.iter().all(|(id, r)| d.node(*id).is_some_and(|n| n.rect == *r)));
                    if unchanged {
                        self.undo.pop();
                    }
                }
                Drag::End { edge, end } => match dpos.and_then(|p| self.drop_target(p).map(|t| (p, t))) {
                    Some((p, target)) => self.move_edge_end(edge, end, p, target),
                    None => self.status = "Drop the arrow end on a shape: both ends must touch a shape".into(),
                },
                Drag::Label { edge, slot, orig, .. } => {
                    let unchanged = self.diagram().and_then(|d| d.edge(edge)).is_none_or(|e| e.label_offsets[slot] == orig);
                    if unchanged {
                        self.undo.pop();
                    }
                }
                _ => {}
            }
        }

        if resp.clicked() {
            let Some(p) = dpos else { return };
            match self.tool.clone() {
                Tool::Place(elem) => {
                    self.add_node(&elem, p);
                    if !shift {
                        self.tool = Tool::Select;
                    }
                }
                Tool::Connect(_) => {}
                Tool::Select => match self.hit(p) {
                    Hit::Node(id) if ui.input(|i| i.modifiers.command) && self.open_shape(id) => {}
                    Hit::Node(id) | Hit::Edge(id) | Hit::Label(id, _) => {
                        if shift {
                            if let Some(i) = self.sel.iter().position(|s| *s == id) {
                                self.sel.remove(i);
                            } else {
                                self.sel.push(id);
                            }
                        } else {
                            self.sel = vec![id];
                        }
                    }
                    Hit::None => self.sel.clear(),
                    _ => {}
                },
            }
        }
        if resp.double_clicked() {
            if let Some(p) = dpos {
                if let Hit::Node(id) | Hit::Edge(id) | Hit::Label(id, _) = self.hit(p) {
                    self.sel = vec![id];
                    self.start_editing_selected();
                }
            }
        }

        if let Some(p) = resp.hover_pos().map(|p| view.to_diagram(p)) {
            let icon = match (&self.tool, &self.drag) {
                (_, Drag::Pan) => CursorIcon::Grabbing,
                (Tool::Place(_) | Tool::Connect(_), _) | (_, Drag::Connect { .. }) => CursorIcon::Crosshair,
                _ => match self.hit(p) {
                    Hit::Handle(_, h) => match h {
                        0 | 7 => CursorIcon::ResizeNwSe,
                        2 | 5 => CursorIcon::ResizeNeSw,
                        1 | 6 => CursorIcon::ResizeVertical,
                        _ => CursorIcon::ResizeHorizontal,
                    },
                    Hit::Connector(_) => CursorIcon::Crosshair,
                    Hit::Node(_) => CursorIcon::Grab,
                    Hit::Edge(_) => CursorIcon::PointingHand,
                    Hit::Label(..) => CursorIcon::Move,
                    Hit::End(..) => CursorIcon::Crosshair,
                    Hit::None => CursorIcon::Default,
                },
            };
            ui.ctx().set_cursor_icon(icon);
        }
    }

    /// The selected nodes plus everything sitting inside selected containers.
    fn moving_set(&self) -> Vec<(u64, [f32; 4])> {
        let Some(d) = self.diagram() else { return vec![] };
        let mut ids: Vec<u64> = self.sel.iter().copied().filter(|id| d.node(*id).is_some()).collect();
        for id in ids.clone() {
            let n = d.node(id).unwrap();
            if shapes::is_container(self.cat.spec(&n.elem).shape()) {
                let r = n.rect();
                for m in &d.nodes {
                    if m.id != id && r.contains_rect(m.rect()) && !ids.contains(&m.id) {
                        ids.push(m.id);
                    }
                }
            }
        }
        ids.iter().filter_map(|id| d.node(*id).map(|n| (n.id, n.rect))).collect()
    }

    fn paint_overlay(&self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response) {
        let view = self.view();
        let Some(d) = self.diagram() else { return };
        let sel_stroke = Stroke::new(1.6, accent());
        for id in &self.sel {
            if let Some(n) = d.node(*id) {
                let r = view.rect_to_screen(n.rect());
                painter.rect_stroke(r, CornerRadius::ZERO, sel_stroke, StrokeKind::Outside);
                if self.sel.len() == 1 {
                    for h in handles(n.rect()) {
                        square_handle(painter, view.to_screen(h), self.dark);
                    }
                    let c = view.to_screen(connector_handle(n.rect()));
                    painter.circle_filled(c, 6.0, accent());
                    painter.circle_stroke(c, 6.0, Stroke::new(2.0, canvas_fill(self.dark)));
                }
            } else if let Some(e) = d.edge(*id) {
                // The connector again in teal, a little heavier, its texts teal and bold (drawn
                // twice, half a pixel apart: the font has one weight).
                let pal = self.palette();
                let mut items = vec![];
                render::edge_items(d, e, &self.cat, &pal, &mut items);
                for it in &mut items {
                    match it {
                        render::Item::Poly { fill, stroke, .. } => {
                            if *fill == Some(pal.ink) {
                                *fill = Some(accent());
                            }
                            if let Some(s) = stroke {
                                s.0 += 0.5;
                                s.1 = accent();
                            }
                        }
                        render::Item::Text { color, .. } => *color = accent(),
                    }
                }
                render::paint(painter, &items, &view);
                items.retain(|i| matches!(i, render::Item::Text { .. }));
                render::paint(painter, &items, &View { origin: view.origin + vec2(0.5, 0.0), pan: view.pan, zoom: view.zoom });
                if let Some(path) = render::edge_path(d, e, &self.cat) {
                    for p in [path[0], path[path.len() - 1]] {
                        square_handle(painter, view.to_screen(p), self.dark);
                    }
                }
                // Moved texts show which connector they still belong to.
                for l in render::edge_labels(d, e, &self.cat) {
                    let r = view.rect_to_screen(l.rect());
                    if e.label_offsets[l.slot] != [0.0, 0.0] {
                        let home = view.to_screen(l.home);
                        let to = r.expand(2.0).clamp(home);
                        painter.extend(egui::Shape::dashed_line(&[home, to], Stroke::new(1.2, accent()), 5.0, 3.0));
                        painter.circle_filled(home, 3.0, accent());
                    }
                }
            }
        }
        let pointer = ui.input(|i| i.pointer.hover_pos());
        match &self.drag {
            Drag::Marquee { start } => {
                if let Some(p) = pointer {
                    let r = Rect::from_two_pos(view.to_screen(*start), p);
                    painter.rect_filled(r, CornerRadius::ZERO, accent().gamma_multiply(0.1));
                    painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, accent()), StrokeKind::Middle);
                }
            }
            Drag::End { edge, end } => {
                let fixed = d.edge(*edge).and_then(|e| render::edge_path(d, e, &self.cat)).map(|p| if *end == 0 { p[p.len() - 1] } else { p[0] });
                if let (Some(p), Some(a)) = (pointer, fixed) {
                    painter.extend(egui::Shape::dashed_line(&[view.to_screen(a), p], Stroke::new(2.0, accent()), 6.0, 4.0));
                    painter.circle_filled(p, 5.0, accent());
                    if let Some(tn) = self.drop_target(view.to_diagram(p)).and_then(|t| d.node(t)) {
                        painter.rect_stroke(view.rect_to_screen(tn.rect()).expand(4.0), CornerRadius::same(2), Stroke::new(2.0, accent()), StrokeKind::Outside);
                    }
                }
            }
            Drag::Connect { from, .. } => {
                if let (Some(p), Some(n)) = (pointer, d.node(*from)) {
                    let a = view.to_screen(n.rect().center());
                    painter.extend(egui::Shape::dashed_line(&[a, p], Stroke::new(2.0, accent()), 6.0, 4.0));
                    if let Some(tn) = self.drop_target(view.to_diagram(p)).and_then(|t| d.node(t)) {
                        painter.rect_stroke(view.rect_to_screen(tn.rect()).expand(4.0), CornerRadius::same(2), Stroke::new(2.0, accent()), StrokeKind::Outside);
                    }
                }
            }
            _ => {}
        }
        if let (Tool::Place(elem), Some(p), true) = (&self.tool, pointer, resp.hovered()) {
            let spec = self.cat.spec(elem);
            let r = Rect::from_center_size(p, spec.size * view.zoom);
            painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.5, accent().gamma_multiply(0.7)), StrokeKind::Middle);
            painter.text(r.center(), Align2::CENTER_CENTER, &spec.label, FontId::proportional(12.0), accent());
        }
    }

    fn inline_editor(&mut self, ui: &mut egui::Ui) {
        let Some((id, mut text)) = self.editing.clone() else { return };
        let view = self.view();
        let Some(d) = self.diagram() else { return };
        let anchor = if let Some(n) = d.node(id) {
            view.rect_to_screen(n.rect())
        } else if let Some(path) = d.edge(id).and_then(|e| render::edge_path(d, e, &self.cat)) {
            let m = view.to_screen(path[0].lerp(path[path.len() - 1], 0.5));
            Rect::from_center_size(m, vec2(160.0, 24.0))
        } else {
            self.editing = None;
            return;
        };
        let width = anchor.width().max(160.0);
        let mut done = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("inline-edit"))
            .fade_in(false)
            .fixed_pos(pos2(anchor.center().x - width / 2.0, anchor.center().y - 16.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(width - 16.0));
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() {
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            cancel = true
                        } else {
                            done = true
                        }
                    }
                });
            });
        if done {
            let old = self.diagram().and_then(|d| d.node(id).map(|n| n.name.clone()).or_else(|| d.edge(id).map(|e| e.name.clone())));
            if old.as_deref() != Some(text.as_str()) {
                self.checkpoint();
                if let Some(d) = self.diagram_mut() {
                    if let Some(n) = d.node_mut(id) {
                        n.name = text;
                    } else if let Some(e) = d.edge_mut(id) {
                        e.name = text;
                    }
                }
            }
            self.editing = None;
        } else if cancel {
            self.editing = None;
        } else {
            self.editing = Some((id, text));
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui) {
        match self.context_hit {
            Hit::Node(_) | Hit::Edge(_) | Hit::Label(..) => {
                if ui.button("Rename").clicked() {
                    self.start_editing_selected();
                    ui.close();
                }
                if ui.button("Duplicate").clicked() {
                    self.duplicate();
                    ui.close();
                }
                if ui.button("Bring to front").clicked() {
                    self.reorder(true);
                    ui.close();
                }
                if ui.button("Send to back").clicked() {
                    self.reorder(false);
                    ui.close();
                }
                ui.separator();
                if ui.button("Delete").clicked() {
                    self.delete_selection();
                    ui.close();
                }
            }
            _ => {
                if ui.add_enabled(!self.clipboard.0.is_empty(), egui::Button::new("Paste")).clicked() {
                    self.paste();
                    ui.close();
                }
                if ui.button("Tidy up layout").clicked() {
                    self.auto_layout();
                    ui.close();
                }
                if ui.button("Fit diagram").clicked() {
                    self.fit_glide();
                    ui.close();
                }
            }
        }
    }

    // ----- dialogs --------------------------------------------------------

    fn new_diagram_window(&mut self, ctx: &egui::Context) {
        let Some(mut nd) = self.new_diagram.take() else { return };
        let mut open = true;
        let mut create: Option<String> = None;
        let shown = egui::Window::new("New diagram")
            .open(&mut open)
            .fade_in(false)
            .fade_out(false)
            .collapsible(false)
            .resizable(false)
            .default_width(620.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let search = ui.add(egui::TextEdit::singleline(&mut nd.query).hint_text(format!("Search {} diagram types", self.cat.diagrams.len())).desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)));
                if ui.memory(|m| m.focused().is_none()) {
                    search.request_focus();
                }
                if search.changed() {
                    // Typing starts a new pick, like the reference list.
                    nd.chosen = None;
                }
                ui.add_space(6.0);
                // Families as chips; a search looks through all of them.
                ui.horizontal_wrapped(|ui| {
                    for f in &self.cat.families {
                        let on = nd.query.is_empty() && &nd.family == f;
                        if ui.add(egui::Button::selectable(on, f.as_str())).clicked() {
                            nd.family = f.clone();
                            nd.query.clear();
                        }
                    }
                });
                ui.add_space(6.0);
                let q = nd.query.to_lowercase();
                let list: Vec<&crate::catalog::DiagramType> =
                    if q.is_empty() { self.cat.diagrams.iter().filter(|d| d.family == nd.family).collect() } else { self.cat.search_types(&q) };
                // While searching, the top row is picked until another is clicked.
                let picked = nd.chosen.clone().or_else(|| (!q.is_empty()).then(|| list.first().map(|d| d.name.clone())).flatten());
                let pal = self.palette();
                egui::ScrollArea::vertical().max_height(400.0).min_scrolled_height(400.0).show(ui, |ui| {
                    for d in &list {
                        let selected = picked.as_deref() == Some(d.name.as_str());
                        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
                        let v = ui.visuals();
                        let bg = if selected { accent().gamma_multiply(0.14) } else if r.hovered() { v.widgets.hovered.weak_bg_fill } else { Color32::TRANSPARENT };
                        ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                        // Preview: the diagram type's first shape, on a soft tile.
                        let tile = Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(48.0, 40.0));
                        ui.painter().rect_filled(tile, CornerRadius::same(6), family_colour(&d.family).gamma_multiply(0.15));
                        if let Some(first) = d.elements.iter().find(|e| !self.cat.spec(e).is_edge()) {
                            paint_icon(ui.painter(), &self.cat.spec(first), tile.shrink2(vec2(8.0, 9.0)), &pal, None);
                        }
                        let x = tile.right() + 12.0;
                        ui.painter().text(pos2(x, rect.top() + 18.0), Align2::LEFT_CENTER, &d.name, FontId::proportional(14.5), v.strong_text_color());
                        // What it's for, told by what it holds.
                        let shapes: Vec<String> = d.elements.iter().map(|e| self.cat.spec(e)).filter(|s| !s.is_edge()).take(4).map(|s| s.label.clone()).collect();
                        let summary = format!("{} · {}", d.family, shapes.join(", "));
                        let galley = ui.painter().layout(summary.clone(), FontId::proportional(12.0), v.weak_text_color(), rect.right() - x - 8.0);
                        let line = galley.rows.first().map(|r| r.text()).unwrap_or_default();
                        let shown = if galley.rows.len() > 1 { format!("{}…", line.trim_end()) } else { summary };
                        ui.painter().text(pos2(x, rect.top() + 37.0), Align2::LEFT_CENTER, shown, FontId::proportional(12.0), v.weak_text_color());
                        if r.clicked() {
                            nd.chosen = Some(d.name.clone());
                        }
                        if r.double_clicked() {
                            create = Some(d.name.clone());
                        }
                    }
                    if list.is_empty() {
                        ui.label(RichText::new("No diagram type matches").weak());
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    create = picked.clone();
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let hint = picked.clone().unwrap_or_else(|| "Diagram name".into());
                    ui.add(egui::TextEdit::singleline(&mut nd.name).hint_text(hint).desired_width(300.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ok = primary(ui, "Create", picked.is_some());
                        if ok.clicked() {
                            create = picked.clone();
                        }
                    });
                });
            });
        if let Some(shown) = shown {
            self.fade_in(ctx, "new-diagram", shown.response.layer_id);
        }
        if let Some(kind) = create {
            self.checkpoint();
            let id = self.project.new_id();
            let count = self.project.diagrams.iter().filter(|d| d.kind == kind).count() + 1;
            let name = if nd.name.trim().is_empty() { format!("{kind} {count}") } else { nd.name.trim().to_string() };
            self.project.diagrams.push(Diagram { connectors: self.new_connectors, ..Diagram::new(id, name, kind.clone()) });
            self.current = self.project.diagrams.len() - 1;
            self.sel.clear();
            self.tool = Tool::Select;
            self.palette_query.clear();
            self.status = format!("Created a {kind}");
            return;
        }
        if open {
            self.new_diagram = Some(nd);
        }
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some((i, mut name)) = self.rename_diagram.take() else { return };
        let mut keep = true;
        let shown = egui::Window::new("Rename diagram").fade_in(false).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(280.0));
            r.request_focus();
            ui.horizontal(|ui| {
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("Rename").clicked() || enter {
                    if i < self.project.diagrams.len() && !name.trim().is_empty() {
                        self.checkpoint();
                        self.project.diagrams[i].name = name.trim().to_string();
                    }
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "rename", shown.response.layer_id);
        }
        if keep {
            self.rename_diagram = Some((i, name));
        }
    }

    /// PDF export: the current diagram or all of them, on pages fitted to each diagram or on A4 or
    /// Letter (turned to suit each diagram).
    fn pdf_window(&mut self, ctx: &egui::Context) {
        let Some(mut opts) = self.pdf_export.take() else { return };
        let mut open = true;
        let mut cancel = false;
        let mut export = false;
        let shown = egui::Window::new("Export PDF").id(egui::Id::unique("pdf-export")).open(&mut open).fade_in(false).fade_out(false).collapsible(false).resizable(false).default_width(300.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            section(ui, "Diagrams");
            ui.horizontal(|ui| {
                let count = self.project.diagrams.len();
                if ui.add(egui::Button::selectable(!opts.all, "Current diagram")).clicked() {
                    opts.all = false;
                }
                if ui.add(egui::Button::selectable(opts.all, format!("All diagrams ({count})"))).clicked() {
                    opts.all = true;
                }
            });
            ui.add_space(8.0);
            section(ui, "Page size");
            ui.horizontal(|ui| {
                for p in pdf::PageSize::ALL {
                    if ui.add(egui::Button::selectable(opts.page == p, p.label())).clicked() {
                        opts.page = p;
                    }
                }
            });
            field_label(ui, if opts.page == pdf::PageSize::Fit { "Each page is as big as its diagram." } else { "Each diagram is fitted to the page, turned to suit its shape." });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary(ui, "Export…", true).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    export = true;
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    cancel = true;
                }
            });
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "pdf", shown.response.layer_id);
        }
        if export {
            match self.pdf_bytes(opts.all, opts.page) {
                Ok(bytes) => {
                    let name = sanitize(if opts.all { &self.project.name } else { self.diagram().map_or("diagram", |d| d.name.as_str()) });
                    self.ask_file(Picked::Bytes(bytes), move || rfd::FileDialog::new().add_filter("PDF document", &["pdf"]).set_file_name(format!("{name}.pdf")).save_file());
                }
                Err(e) => self.status = e,
            }
        } else if open && !cancel {
            self.pdf_export = Some(opts);
        }
    }

    /// The diagrams' names, in project order.
    #[cfg(test)]
    pub fn diagram_names(&self) -> Vec<String> {
        self.project.diagrams.iter().map(|d| d.name.clone()).collect()
    }

    /// The current diagram, or every diagram in project order, as a PDF.
    pub fn pdf_bytes(&self, all: bool, page: pdf::PageSize) -> Result<Vec<u8>, String> {
        let list: Vec<&Diagram> = if all { self.project.diagrams.iter().collect() } else { self.diagram().into_iter().collect() };
        let title = if all { self.project.name.clone() } else { list.first().map_or(String::new(), |d| d.name.clone()) };
        pdf::export(&list, &self.cat, page, &title)
    }

    /// The notice after pasting or duplicating more than BIG_PASTE shapes, with "Don't show again"
    /// for the rest of the session.
    fn big_paste_window(&mut self, ctx: &egui::Context) {
        let Some((verb, count)) = self.big_paste else { return };
        let mut done = false;
        let shown = egui::Window::new(format!("{verb} Large Number of Shapes")).fade_in(false).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.label(format!("You are going to {} {count} shapes which may take a long time.", verb.to_lowercase()));
            ui.add_space(8.0);
            check(ui, &mut self.big_paste_quiet, "Don't show again");
            ui.add_space(4.0);
            done = primary(ui, "OK", true).clicked();
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "big-paste", shown.response.layer_id);
        }
        if done {
            self.big_paste = None;
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        if matches!(self.confirm, Pending::None) {
            return;
        }
        let mut choice = None;
        let shown = egui::Window::new("Unsaved changes").fade_in(false).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.label(format!("“{}” has changes that aren't saved yet.", self.project.name));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, "Save", true).clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(2);
                }
            });
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "confirm", shown.response.layer_id);
        }
        let Some(c) = choice else { return };
        let action = std::mem::replace(&mut self.confirm, Pending::None);
        match c {
            0 => self.save(false, action),
            1 if matches!(action, Pending::Quit) => {
                self.saved = self.project.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            1 => self.run_pending(action),
            // Cancelling a quit also cancels the restart that asked for it.
            _ => self.restart = false,
        }
    }
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

/// The padding inside text fields.
const FIELD_MARGIN: Vec2 = vec2(8.0, 6.0);

/// A section heading: small grey capitals, spaced out.
fn section(ui: &mut egui::Ui, text: &str) {
    let dark = ui.visuals().dark_mode;
    let grey = muted(dark);
    let words = |colour: Color32| RichText::new(text.to_uppercase()).size(11.0).extra_letter_spacing(0.9).color(colour);
    ui.label(words(theme::mix(grey, accent(), 0.65)));
}

/// Words in a small filled pill of a fixed height, whatever the row around it.
fn pill(ui: &mut egui::Ui, text: RichText, fill: Color32, round: u8) {
    let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 14.0, 19.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(round), fill);
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, Color32::WHITE);
}

/// The top of the properties: what is selected, and how many.
fn props_header(ui: &mut egui::Ui, what: &str, count: usize) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{count} selected")).size(12.0).weak());
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                section(ui, what);
            });
        });
    });
    ui.add_space(4.0);
}

/// The small grey name above a field.
fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).size(12.0).weak());
}

/// A full-width, one-line text field.
fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(FIELD_MARGIN)
}

/// The original's search box is a pill: its corners are as round as it is tall (30 px), and
/// the pointer passing over it changes nothing (vpplatform `v.crr.bl`: `fillRoundRect` and
/// `drawRoundRect` with arc `f` = 30 in `paintComponent`, `static {}` bytecode 8-13; empty
/// `mouseEntered`/`mouseExited`).
const SEARCH_HEIGHT: f32 = 30.0;

/// A full-width search box, round at both ends.
fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.scope(|ui| {
        let round = CornerRadius::same((SEARCH_HEIGHT / 2.0) as u8);
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = round;
        }
        w.hovered = w.inactive;
        let pad = vec2(SEARCH_HEIGHT / 2.0 - 3.0, FIELD_MARGIN.y);
        ui.add(field(text).hint_text(hint).margin(pad).min_size(vec2(0.0, SEARCH_HEIGHT)))
    })
    .inner
}

/// Text that can't be edited, in the same box as a field.
fn read_only(ui: &mut egui::Ui, text: &str) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new().fill(ui.visuals().text_edit_bg_color()).stroke(Stroke::new(1.0, hairline(dark))).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(text).truncate()).on_hover_text(text);
    });
}

/// The main action's button: one solid colour with white words, a little lighter under the
/// pointer.
fn primary(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let (fill, words) = theme::primary();
    let under = ui.painter().add(egui::Shape::Noop);
    let resp = ui.add_enabled(enabled, egui::Button::new(RichText::new(text).size(14.0).color(words)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE));
    let lift = ui.ctx().animate_bool(resp.id.with("lift"), enabled && resp.hovered()) * 0.14;
    let fill = theme::mix(fill, theme::primary_lift(), lift).gamma_multiply(if enabled { 1.0 } else { 0.45 });
    ui.painter().set(under, egui::Shape::rect_filled(resp.rect, CornerRadius::same(theme::RADIUS), fill));
    resp
}

/// Words in a heavier weight. The font has one weight, so they are drawn twice, slightly apart.
fn bold_label(ui: &mut egui::Ui, text: &str, size: f32, colour: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(size), colour);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(0.5, 0.0), Sense::hover());
    for dx in [0.0, 0.5] {
        ui.painter().galley(rect.min + vec2(dx, 0.0), galley.clone(), colour);
    }
}

/// A tick box for a panel kept as "hidden": ticked while it shows, its shortcut on hover.
fn toggle_shown(ui: &mut egui::Ui, hide: &mut bool, text: &str, shortcut: &str) {
    let mut shown = !*hide;
    check(ui, &mut shown, text).on_hover_text(shortcut);
    *hide = !shown;
}

/// A tick box: filled with a white tick when on.
fn check(ui: &mut egui::Ui, on: &mut bool, text: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let colour = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(14.0), colour);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(16.0 + 9.0 + galley.size().x, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let b = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(16.0, 16.0));
    let p = ui.painter();
    if *on {
        p.rect_filled(b, CornerRadius::same(4), accent());
        let tick = vec![b.left_top() + vec2(4.0, 8.3), b.left_top() + vec2(6.9, 11.2), b.left_top() + vec2(12.0, 5.2)];
        // The bright accent of the dark mode wants a dark tick.
        p.add(egui::Shape::line(tick, Stroke::new(1.7, theme::on_accent(dark))));
    } else {
        let line = if resp.hovered() { muted(dark) } else { ui.visuals().widgets.inactive.bg_stroke.color };
        p.rect(b, CornerRadius::same(4), ui.visuals().text_edit_bg_color(), Stroke::new(1.0, line), StrokeKind::Inside);
    }
    p.galley(pos2(b.right() + 9.0, rect.center().y - galley.size().y / 2.0), galley, colour);
    resp
}

/// The arrow of a drop-down: a thin chevron.
fn chevron(ui: &egui::Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, _open: bool) {
    let c = rect.center();
    let pts = vec![c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0), c + vec2(3.5, -1.5)];
    ui.painter().add(egui::Shape::line(pts, Stroke::new(1.4, visuals.fg_stroke.color)));
}

/// A small square handle on a selected shape or at a selected connector's ends.
fn square_handle(painter: &egui::Painter, at: Pos2, dark: bool) {
    let r = Rect::from_center_size(at, vec2(7.0, 7.0));
    painter.rect(r, CornerRadius::ZERO, canvas_fill(dark), Stroke::new(1.5, accent()), StrokeKind::Middle);
}

/// The side of the board the properties bar stands at.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PropsSide {
    Left,
    #[default]
    Right,
    Bottom,
}

/// What the list panel beside the rail lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Diagrams,
    Shapes,
}

#[derive(Clone, Copy)]
enum Icon {
    Undo,
    Redo,
    Gear,
    Plus,
    Search,
    Keyboard,
    /// A window with a bar at one side, filled while that bar shows.
    PanelLeft(bool),
    PanelRight(bool),
    Layers,
    Shapes,
    Grip,
    Close,
    ChevronRight,
    ChevronDown,
}

/// A button that is only a small line drawing, with a soft tile behind it on hover. `tint`
/// draws it in a given colour (on a coloured bar, say) rather than the usual icon grey.
/// How far a pressed button's picture moves down and right, in points: the original's toolbar
/// painter adds 1 to the icon and text position while the button is armed, pressed or selected
/// (vpplatform `v.bsd.q.a(Graphics, JComponent, v.bsd.u)`, bytecode 112-145).
const PRESS_SHIFT: f32 = 1.0;

fn icon_button(ui: &mut egui::Ui, icon: Icon, enabled: bool, tip: &str, tint: Option<Color32>) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let lit = ui.ctx().animate_bool(resp.id, enabled && resp.hovered());
    if lit > 0.0 {
        paint_glass(p, rect, 6, lit, dark);
    }
    let colour = match (tint, enabled) {
        (Some(t), true) => t,
        (Some(t), false) => t.gamma_multiply(0.45),
        (None, true) => icon_ink(dark),
        (None, false) => muted(dark).gamma_multiply(0.5),
    };
    // A pressed button's picture sinks by a point, down and to the right, as the original's
    // toolbar buttons do.
    let pressed = enabled && resp.is_pointer_button_down_on();
    let c = rect.center() + if pressed { vec2(PRESS_SHIFT, PRESS_SHIFT) } else { Vec2::ZERO };
    draw_icon(p, c, icon, colour);
    resp.on_hover_text(tip)
}

/// One of the small line drawings, centred on `c`.
fn draw_icon(p: &egui::Painter, c: Pos2, icon: Icon, colour: Color32) {
    let w = Stroke::new(1.5, colour);
    match icon {
        Icon::Undo | Icon::Redo => {
            // An arrow that leaves to one side and curls back underneath.
            let s = if matches!(icon, Icon::Undo) { 1.0 } else { -1.0 };
            let at = |x: f32, y: f32| c + vec2(x * s, y);
            p.add(egui::Shape::line(vec![at(-3.0, -6.0), at(-6.5, -2.5), at(-3.0, 1.0)], w));
            let mut pts = vec![at(-6.5, -2.5)];
            for i in 0..=12 {
                let a = (-90.0 + 15.0 * i as f32).to_radians();
                pts.push(at(2.5 + 4.0 * a.cos(), 1.5 + 4.0 * a.sin()));
            }
            pts.push(at(-1.5, 5.5));
            p.add(egui::Shape::line(pts, w));
        }
        Icon::Gear => {
            // A cog: eight teeth around a ring, and the hole for its axle.
            const TEETH: usize = 8;
            let (outer, inner) = (7.6, 5.6);
            let step = std::f32::consts::TAU / TEETH as f32;
            let mut pts = vec![];
            for i in 0..TEETH {
                let a = step * i as f32;
                // Each tooth is narrower at its tip than at its root.
                for (r, da) in [(inner, -0.27), (outer, -0.16), (outer, 0.16), (inner, 0.27)] {
                    pts.push(c + vec2((a + da).cos(), (a + da).sin()) * r);
                }
            }
            p.add(egui::Shape::closed_line(pts, Stroke::new(1.4, colour)));
            p.circle_stroke(c, 2.4, Stroke::new(1.4, colour));
        }
        Icon::Plus => {
            p.line_segment([c - vec2(5.5, 0.0), c + vec2(5.5, 0.0)], w);
            p.line_segment([c - vec2(0.0, 5.5), c + vec2(0.0, 5.5)], w);
        }
        Icon::Search => paint_magnifier(p, c, 1.0, w),
        Icon::Keyboard => {
            // A keyboard: a rounded outline, two rows of keys and a space bar.
            p.rect_stroke(Rect::from_center_size(c, vec2(17.0, 12.0)), CornerRadius::same(2), w, StrokeKind::Middle);
            for (row, y) in [(4, -2.5), (3, 0.5)] {
                for i in 0..row {
                    let x = (i as f32 - (row - 1) as f32 / 2.0) * 3.5;
                    p.circle_filled(c + vec2(x, y), 0.9, colour);
                }
            }
            p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, 3.5)], w);
        }
        Icon::PanelLeft(on) | Icon::PanelRight(on) => {
            let s = if matches!(icon, Icon::PanelLeft(_)) { -1.0 } else { 1.0 };
            let frame = Rect::from_center_size(c, vec2(16.0, 13.0));
            p.rect_stroke(frame, CornerRadius::same(3), w, StrokeKind::Middle);
            let x = c.x + s * 2.5;
            p.line_segment([pos2(x, frame.top()), pos2(x, frame.bottom())], w);
            if on {
                let bar = Rect::from_min_max(pos2(x.min(c.x + s * 8.0), frame.top()), pos2(x.max(c.x + s * 8.0), frame.bottom()));
                p.rect_filled(bar.shrink(1.6), CornerRadius::same(1), colour);
            }
        }
        Icon::Layers => {
            // Sheets lying on each other.
            let sheet = |y: f32| vec![c + vec2(0.0, y - 3.5), c + vec2(7.0, y), c + vec2(0.0, y + 3.5), c + vec2(-7.0, y)];
            p.add(egui::Shape::closed_line(sheet(-3.0), w));
            p.add(egui::Shape::line(vec![c + vec2(-7.0, 1.0), c + vec2(0.0, 4.5), c + vec2(7.0, 1.0)], w));
            p.add(egui::Shape::line(vec![c + vec2(-7.0, 4.5), c + vec2(0.0, 8.0), c + vec2(7.0, 4.5)], w));
        }
        Icon::Shapes => {
            p.rect_stroke(Rect::from_min_max(c + vec2(-7.5, -7.5), c + vec2(1.0, 1.0)), CornerRadius::same(2), w, StrokeKind::Middle);
            p.circle_stroke(c + vec2(3.0, 3.0), 4.5, w);
        }
        Icon::Grip => {
            for x in [-2.5, 2.5] {
                for y in [-5.0, 0.0, 5.0] {
                    p.circle_filled(c + vec2(x, y), 1.2, colour);
                }
            }
        }
        Icon::Close => {
            p.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], w);
            p.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], w);
        }
        Icon::ChevronRight => {
            p.add(egui::Shape::line(vec![c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)], w));
        }
        Icon::ChevronDown => {
            p.add(egui::Shape::line(vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], w));
        }
    }
}

/// How round the bars beside the board are.
const CARD_ROUND: u8 = 10;

/// A faint tint over `rect`, for a button or a row under the pointer. `lit` (0 to 1) fades it in.
fn paint_glass(p: &egui::Painter, rect: Rect, round: u8, lit: f32, dark: bool) {
    if lit > 0.0 {
        p.rect_filled(rect, CornerRadius::same(round), theme::glass_hover(dark).gamma_multiply(lit));
    }
}

/// Fast at first, settling.
fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Slow away, fast through the middle, slow to arrive.
fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Make everything drawn on `layer` so far this frame see-through by `alpha` (0 clear, 1 as
/// drawn).
fn fade_layer(ctx: &egui::Context, layer: egui::LayerId, alpha: f32) {
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let count = list.all_entries().len();
        for i in 0..count {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                egui::epaint::shape_transform::adjust_colors(&mut s.shape, move |c| {
                    if *c != Color32::PLACEHOLDER {
                        *c = c.gamma_multiply(alpha);
                    }
                });
            });
        }
    });
}

/// A diagram type in words for the status line: "Class Diagram" becomes "Class diagram".
fn kind_sentence(kind: &str) -> String {
    match kind.strip_suffix(" Diagram") {
        Some(what) => format!("{what} diagram"),
        None => kind.to_string(),
    }
}

fn apply_style(ctx: &egui::Context, dark: bool, motion: bool) {
    let mut visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let (panel, line, text) = (panel_fill(dark), hairline(dark), ink(dark));
    // Chosen things get a soft fill and words in the accent; a focused field an accent outline.
    visuals.selection.bg_fill = row_fill(dark);
    visuals.selection.stroke = Stroke::new(1.0, accent());
    visuals.hyperlink_color = theme::link();
    let r = CornerRadius::same(theme::RADIUS);
    visuals.widgets.noninteractive.corner_radius = r;
    visuals.widgets.inactive.corner_radius = r;
    visuals.widgets.hovered.corner_radius = r;
    visuals.widgets.active.corner_radius = r;
    visuals.widgets.open.corner_radius = r;
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    // Buttons and fields are outlined: the panel's fill with a hairline border, a light grey on hover.
    let (hover, field, edge) = (theme::hover_fill(dark), theme::field_fill(dark), theme::edge(dark));
    visuals.panel_fill = panel;
    visuals.window_fill = panel;
    visuals.window_stroke = Stroke::new(1.0, line);
    visuals.extreme_bg_color = field;
    visuals.text_edit_bg_color = Some(field);
    visuals.faint_bg_color = hover;
    visuals.weak_text_color = Some(muted(dark));
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line);
    visuals.widgets.noninteractive.fg_stroke.color = theme::body_ink(dark);
    visuals.widgets.inactive.fg_stroke.color = text;
    visuals.widgets.hovered.fg_stroke.color = text;
    visuals.widgets.active.fg_stroke.color = text;
    visuals.widgets.open.fg_stroke.color = text;
    visuals.widgets.inactive.weak_bg_fill = panel;
    visuals.widgets.inactive.bg_fill = panel;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, line);
    // Under the pointer a button turns to clear glass: a faint see-through tint, no edge.
    let glass = theme::glass_hover(dark);
    visuals.widgets.hovered.weak_bg_fill = glass;
    visuals.widgets.hovered.bg_fill = glass;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.open.weak_bg_fill = glass;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, edge);
    visuals.widgets.active.weak_bg_fill = hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, edge);
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        // Hover fills fade over this long; no time at all when motion is reduced.
        s.animation_time = if motion { HOVER_SECS } else { 0.0 };
    });
}

/// The app's mark: a teal rounded square, a blue circle and an amber diamond that overlap, each
/// overlap in its own darker colour. It is the same picture as the app icon
/// (packaging/visualcraft.svg, whose 256-unit coordinates these are, cropped to the mark as the
/// 16 and 32 px icon files are), so the top bar, the window and the launcher all show one icon.
/// The colours are the look's (greys in Mono). Everything is a filled outline, so it stays sharp
/// at any scale.
fn paint_logo(p: &egui::Painter, r: Rect, dark: bool) {
    use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, TAU};
    const CROP: (f32, f32, f32) = (18.0, 14.0, 222.0);
    let k = r.width().min(r.height()) / CROP.2;
    let o = r.center() - vec2(CROP.0 + CROP.2 / 2.0, CROP.1 + CROP.2 / 2.0) * k;
    // Outlines in icon units, clockwise on screen.
    let rounded = |c: Pos2, half: f32, radius: f32| -> Vec<Pos2> {
        let inner = half - radius;
        let mut pts = Vec::with_capacity(4 * 9);
        for (corner, (sx, sy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
            for i in 0..=8 {
                let t = (corner as f32 + i as f32 / 8.0) * FRAC_PI_2;
                pts.push(pos2(c.x + sx * inner + radius * t.cos(), c.y + sy * inner + radius * t.sin()));
            }
        }
        pts
    };
    let square = rounded(pos2(86.0, 90.0), 64.0, 28.0);
    let circle: Vec<Pos2> = (0..64)
        .map(|i| {
            let t = i as f32 / 64.0 * TAU;
            pos2(170.0 + 66.0 * t.cos(), 104.0 + 66.0 * t.sin())
        })
        .collect();
    // The diamond is a rounded square turned 45 degrees about its centre.
    let centre = pos2(112.0, 160.0);
    let diamond: Vec<Pos2> = rounded(centre, 50.0, 18.0)
        .into_iter()
        .map(|q| {
            let d = q - centre;
            centre + vec2(d.x - d.y, d.x + d.y) * FRAC_1_SQRT_2
        })
        .collect();
    let [square_fill, circle_fill, square_circle_fill, diamond_fill, diamond_square_fill, diamond_circle_fill, all_fill] = theme::logo(dark);
    let fill = |pts: &[Pos2], colour: Color32| {
        if pts.len() >= 3 {
            let pts = pts.iter().map(|q| o + q.to_vec2() * k).collect();
            p.add(egui::Shape::convex_polygon(pts, colour, Stroke::NONE));
        }
    };
    let square_circle = convex_overlap(&square, &circle);
    let diamond_square = convex_overlap(&diamond, &square);
    let diamond_circle = convex_overlap(&diamond, &circle);
    fill(&square, square_fill);
    fill(&circle, circle_fill);
    fill(&square_circle, square_circle_fill);
    fill(&diamond, diamond_fill);
    fill(&diamond_square, diamond_square_fill);
    fill(&diamond_circle, diamond_circle_fill);
    fill(&convex_overlap(&diamond_square, &circle), all_fill);
}

/// The part two convex outlines share (both clockwise on screen): `a` cut by each edge of `b`.
fn convex_overlap(a: &[Pos2], b: &[Pos2]) -> Vec<Pos2> {
    let mut out = a.to_vec();
    for (i, &e0) in b.iter().enumerate() {
        let e1 = b[(i + 1) % b.len()];
        let edge = e1 - e0;
        // Positive on the inner side of the edge.
        let side = |q: Pos2| edge.x * (q.y - e0.y) - edge.y * (q.x - e0.x);
        let input = std::mem::take(&mut out);
        for (j, &cur) in input.iter().enumerate() {
            let prev = input[(j + input.len() - 1) % input.len()];
            let (sp, sc) = (side(prev), side(cur));
            if (sp >= 0.0) != (sc >= 0.0) {
                out.push(prev + (cur - prev) * (sp / (sp - sc)));
            }
            if sc >= 0.0 {
                out.push(cur);
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

/// A small line picture of a diagram type: a class box for class diagrams, lifelines for
/// sequence diagrams, an oval for use cases and so on. Types without a picture of their own show
/// their first letter.
fn paint_kind_glyph(p: &egui::Painter, r: Rect, kind: &str, col: Color32) {
    let k = kind.to_lowercase();
    let w = Stroke::new(1.2, col);
    let c = r.center();
    let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
    let line = |a: Pos2, b: Pos2| p.line_segment([a, b], w);
    let has = |words: &[&str]| words.iter().any(|x| k.contains(x));
    if has(&["sequence", "communication", "interaction overview", "timing"]) {
        // Two lifelines with a message between them.
        for x in [0.3, 0.7] {
            p.rect_filled(Rect::from_center_size(at(x, 0.24), vec2(4.0, 2.6)), CornerRadius::ZERO, col);
            line(at(x, 0.36), at(x, 0.84));
        }
        line(at(0.3, 0.58), at(0.7, 0.58));
        line(at(0.7, 0.58), at(0.58, 0.48));
    } else if has(&["use case", "requirement"]) {
        p.add(egui::Shape::ellipse_stroke(c, vec2(r.width() * 0.36, r.height() * 0.22), w));
    } else if has(&["activity", "business process", "bpmn", "flowchart", "process flow", "data flow"]) {
        // A rounded action, a flow and a decision diamond.
        p.rect_stroke(Rect::from_center_size(at(0.5, 0.26), vec2(r.width() * 0.56, r.height() * 0.24)), CornerRadius::same(2), w, StrokeKind::Middle);
        line(at(0.5, 0.38), at(0.5, 0.54));
        p.add(egui::Shape::closed_line(vec![at(0.5, 0.54), at(0.7, 0.7), at(0.5, 0.86), at(0.3, 0.7)], w));
    } else if has(&["state", "machine"]) {
        p.circle_filled(at(0.24, 0.5), 1.8, col);
        p.rect_stroke(Rect::from_center_size(at(0.62, 0.5), vec2(r.width() * 0.5, r.height() * 0.36)), CornerRadius::same(3), w, StrokeKind::Middle);
    } else if has(&["package", "model", "profile"]) {
        // A folder.
        p.rect_stroke(Rect::from_min_max(at(0.2, 0.36), at(0.8, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        p.rect_stroke(Rect::from_min_max(at(0.2, 0.22), at(0.46, 0.36)), CornerRadius::ZERO, w, StrokeKind::Middle);
    } else if has(&["component"]) {
        p.rect_stroke(Rect::from_min_max(at(0.32, 0.2), at(0.8, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        for y in [0.36, 0.6] {
            p.rect_filled(Rect::from_center_size(at(0.32, y), vec2(5.0, 2.6)), CornerRadius::ZERO, col);
        }
    } else if has(&["deployment", "network", "infrastructure"]) {
        // A 3D node box.
        p.rect_stroke(Rect::from_min_max(at(0.2, 0.36), at(0.66, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        p.add(egui::Shape::line(vec![at(0.2, 0.36), at(0.34, 0.22), at(0.8, 0.22), at(0.8, 0.66), at(0.66, 0.8)], w));
        line(at(0.66, 0.36), at(0.8, 0.22));
    } else if has(&["entity relationship", "erd", "database", "data model"]) {
        // A table with a header row.
        p.rect_stroke(Rect::from_min_max(at(0.2, 0.22), at(0.8, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        line(at(0.2, 0.42), at(0.8, 0.42));
        line(at(0.44, 0.42), at(0.44, 0.8));
    } else if has(&["class", "object", "composite structure", "domain"]) {
        // A class box with its name and member compartments.
        p.rect_stroke(Rect::from_min_max(at(0.24, 0.2), at(0.76, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        line(at(0.24, 0.4), at(0.76, 0.4));
        line(at(0.24, 0.6), at(0.76, 0.6));
    } else {
        let letter: String = kind.chars().take(1).collect();
        p.text(c, Align2::CENTER_CENTER, letter, FontId::proportional(10.0), col);
    }
}

/// A full-width, left-aligned list entry: a small grey picture of its diagram type and its name.
/// The open diagram's row has a soft fill.
#[allow(dead_code)]
fn list_row(ui: &mut egui::Ui, selected: bool, kind: &str, text: &str, family: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let dark = ui.visuals().dark_mode;
    let round = CornerRadius::same(theme::RADIUS);
    let lit = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, round, row_fill(dark));
    } else if lit > 0.0 {
        paint_glass(p, rect, theme::RADIUS, lit, dark);
    }
    // The diagram type's picture on a round tile in its family's colour.
    let glyph = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(18.0, 18.0));
    let tile = Rect::from_center_size(glyph.center() + vec2(2.0, 0.0), vec2(24.0, 24.0));
    let line = if dark { theme::mix(family, Color32::WHITE, 0.45) } else { theme::mix(family, Color32::BLACK, 0.22) };
    p.circle_filled(tile.center(), 12.5, theme::mix(panel_fill(dark), family, if dark { 0.3 } else { 0.2 }));
    paint_kind_glyph(p, tile.shrink(5.0), kind, line);
    let x = tile.right() + 9.0;
    let color = if selected { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let font = FontId::proportional(14.0);
    let galley = p.layout(text.to_string(), font.clone(), color, rect.right() - x - 8.0);
    let row = galley.rows.first().map(|r| r.text()).unwrap_or_default();
    let shown = if galley.rows.len() > 1 { format!("{}…", row.trim_end()) } else { text.to_string() };
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, shown, font, color);
    resp
}

/// Draws a tiny preview of an element. With `mono` (a line colour and the colour behind it) it
/// is an outline only: every stroke in the line colour, solid parts filled with it, the rest
/// with the background.
fn paint_icon(painter: &egui::Painter, spec: &ElementSpec, r: Rect, pal: &Palette, mono: Option<(Color32, Color32)>) {
    let mut items = vec![];
    let view = match spec.kind {
        Kind::Edge(_) => {
            // Tiny (not zero-sized) end shapes so the boundary maths stays finite.
            let dot = |id: u64, x: f32| Node { id, elem: "Gate".into(), name: String::new(), stereotype: String::new(), body: String::new(), doc: String::new(), rect: [x - 1.0, -1.0, 2.0, 2.0], fill: None, props: vec![], link: None };
            let d = Diagram {
                nodes: vec![dot(1, 0.0), dot(2, r.width())],
                edges: vec![Edge { id: 3, elem: spec.id.clone(), from: 1, to: 2, name: String::new(), doc: String::new(), from_label: String::new(), to_label: String::new(), route: vec![], label_offsets: Default::default(), style: None }],
                ..Diagram::new(0, String::new(), String::new())
            };
            render::edge_items(&d, &d.edges[0], icon_catalog(), pal, &mut items);
            View { origin: pos2(r.left(), r.center().y), pan: Vec2::ZERO, zoom: 1.0 }
        }
        Kind::Node(_) => {
            let aspect = spec.size.x / spec.size.y;
            let (w, h) = if aspect > r.width() / r.height() { (r.width(), r.width() / aspect) } else { (r.height() * aspect, r.height()) };
            let node = Node { id: 0, elem: spec.id.clone(), name: String::new(), stereotype: String::new(), body: String::new(), doc: String::new(), rect: [0.0, 0.0, spec.size.x, spec.size.y], fill: None, props: vec![], link: None };
            let mut s = spec.clone();
            s.keyword = None;
            render::node_items(&node, &s, pal, &mut items);
            View { origin: r.center() - vec2(w, h) / 2.0, pan: Vec2::ZERO, zoom: w / spec.size.x }
        }
    };
    items.retain(|i| matches!(i, render::Item::Poly { .. }));
    if let Some((line, behind)) = mono {
        for it in &mut items {
            if let render::Item::Poly { fill, stroke, .. } = it {
                if let Some(f) = fill {
                    let solid = *f == pal.ink || (f.a() > 200 && f.r().max(f.g()).max(f.b()) < 110);
                    *f = if solid { line } else { behind };
                }
                if let Some(s) = stroke {
                    *s = (1.2 / view.zoom, line, s.2);
                }
            }
        }
    }
    render::paint(painter, &items, &view);
}

fn icon_catalog() -> &'static Catalog {
    static CAT: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
    CAT.get_or_init(Catalog::load)
}

fn handles(r: Rect) -> [Pos2; 8] {
    let c = r.center();
    [
        r.left_top(), pos2(c.x, r.top()), r.right_top(),
        pos2(r.left(), c.y), pos2(r.right(), c.y),
        r.left_bottom(), pos2(c.x, r.bottom()), r.right_bottom(),
    ]
}

fn connector_handle(r: Rect) -> Pos2 {
    pos2(r.right() + 16.0, r.center().y)
}

fn node_contains(shape: Shape, r: Rect, p: Pos2, tol: f32) -> bool {
    if shapes::is_container(shape) {
        // Containers are grabbed by their border or title strip, so shapes inside stay clickable.
        let outer = r.expand(tol);
        let left = if shape == Shape::PoolH { 30.0 } else { 8.0 };
        let top = if shape == Shape::PoolH { 8.0 } else { 28.0 };
        let inner = Rect::from_min_max(pos2(r.left() + left, r.top() + top), pos2(r.right() - 8.0, r.bottom() - 8.0));
        return outer.contains(p) && !inner.contains(p);
    }
    let mut r = if r.width() < 20.0 || r.height() < 20.0 { r.expand(6.0) } else { r };
    if shapes::label_at(shape) == shapes::LabelAt::Below {
        r.max.y += 16.0;
    }
    r.expand(tol * 0.5).contains(p)
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

/// The area worth showing or exporting: every shape plus room for labels and self-loops.
fn export_bounds(d: &Diagram) -> Option<Rect> {
    d.bounds().map(|b| b.expand2(vec2(50.0, 26.0)))
}

fn sanitize(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    let t = t.trim().to_string();
    if t.is_empty() {
        "diagram".into()
    } else {
        t
    }
}

fn save_png(img: &ColorImage, crop: Option<Rect>, path: &std::path::Path) -> Result<(), String> {
    let [w, h] = img.resolution();
    let (x0, y0, x1, y1) = match crop {
        Some(c) => (
            (c.left().max(0.0) as usize).min(w),
            (c.top().max(0.0) as usize).min(h),
            (c.right().max(0.0) as usize).min(w),
            (c.bottom().max(0.0) as usize).min(h),
        ),
        None => (0, 0, w, h),
    };
    if x1 <= x0 || y1 <= y0 {
        return Err("empty picture".into());
    }
    let mut buf = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        for x in x0..x1 {
            let c = img.pixels()[y * w + x];
            buf.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
        }
    }
    image::save_buffer(path, &buf, (x1 - x0) as u32, (y1 - y0) as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("visualcraft"))
}

/// Settings remembered between runs (settings.json in the config folder).
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Prefs {
    dark: bool,
    /// Mono, Soft or Catppuccin; a file that names none gets the default.
    look: theme::Look,
    /// Follow the system's light or dark theme (overrides `dark`).
    system_theme: bool,
    /// Interface size: 1.0 is 100 %.
    ui_scale: f32,
    show_grid: bool,
    snap: bool,
    /// Grid spacing in diagram units.
    grid: f32,
    show_props: bool,
    hide_left: bool,
    hide_right: bool,
    /// The side of the board the properties bar stands at.
    props_side: PropsSide,
    /// Read only: files from before the bar could stand at the bottom said just whether it stood
    /// at the left.
    #[serde(skip_serializing)]
    props_left: bool,
    /// How wide the list panel and the properties bar are, and how tall the properties bar is
    /// at the bottom.
    left_width: f32,
    props_width: f32,
    props_height: f32,
    scroll_zooms: bool,
    /// Connector style a new diagram starts with.
    new_connectors: model::ConnectorStyle,
    /// Open the last project again when starting.
    reopen_last: bool,
    /// Save a VisualCraft project with unsaved changes every so many minutes; 0 is off.
    autosave_minutes: u32,
    /// Look for a newer release on GitHub at start.
    check_updates: bool,
    /// Shapes catch on each other's edges, centres and gaps while dragged.
    align_guides: bool,
    /// The overview in the canvas corner.
    minimap: bool,
    /// No glides, pulses or fades.
    reduce_motion: bool,
    /// The text editor pane: open, how wide, and in which language.
    text_pane: bool,
    text_pane_width: f32,
    text_lang: interop::live::Lang,
    /// Shortcuts the person changed; the rest keep their defaults.
    shortcuts: Keymap,
    /// Which arrangement of the bars these settings were saved with. A file from before it
    /// existed reads as 0.
    #[serde(default)]
    layout: u32,
}

/// The arrangement of the bars: 1 is the icon rail with a movable properties bar (0.8.3).
const LAYOUT_VERSION: u32 = 1;

impl Prefs {
    /// Where the properties bar stands; an older file's "at the left" still counts.
    fn side(&self) -> PropsSide {
        if self.props_left && self.props_side == PropsSide::default() {
            PropsSide::Left
        } else {
            self.props_side
        }
    }

    /// Settings saved with an older arrangement show the properties bar again, as the original
    /// shows its Property pane again when its saved layout is older than the current one
    /// (lib01 `v.axy.az.a(v.drn.x, DockingManager, String, int, v.ddc.ap)`: below layout
    /// 20171026 a hidden "Property" frame is made visible, bytecode 2-29).
    fn upgrade_layout(mut self) -> Self {
        if self.layout < LAYOUT_VERSION {
            self.hide_right = false;
            self.layout = LAYOUT_VERSION;
        }
        self
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            dark: false,
            look: theme::Look::default(),
            system_theme: false,
            ui_scale: 1.0,
            show_grid: false,
            snap: false,
            grid: GRID,
            show_props: false,
            hide_left: false,
            hide_right: false,
            props_side: PropsSide::default(),
            props_left: false,
            left_width: chrome::PANEL,
            props_width: chrome::PROPS,
            props_height: chrome::PROPS_HEIGHT,
            scroll_zooms: false,
            new_connectors: model::ConnectorStyle::default(),
            reopen_last: false,
            autosave_minutes: 0,
            check_updates: true,
            align_guides: true,
            minimap: true,
            reduce_motion: false,
            text_pane: false,
            text_pane_width: textpane::DEFAULT_WIDTH,
            text_lang: interop::live::Lang::Mermaid,
            shortcuts: Keymap::default(),
            layout: LAYOUT_VERSION,
        }
    }
}

const MINIMAP_TIP: &str = "An overview in the canvas corner while part of the diagram is out of view. Click it or drag its frame to go there.";

/// Interface sizes offered in Settings: the reference steps 1, 1.25, 1.5, 1.75 and 2, plus a few
/// smaller and in-between sizes.
const UI_SCALES: [f32; 8] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
/// Grid spacings offered in Settings (the reference default is 10).
const GRID_SIZES: [f32; 5] = [5.0, 10.0, 20.0, 25.0, 50.0];
/// Autosave choices in Settings: the longest wait in minutes after the first unsaved change
/// (0 is off). The reference app waits at most 2 minutes.
const AUTOSAVE_MINUTES: [u32; 5] = [0, 1, 2, 5, 10];
/// Autosave comes this long after the last change.
const AUTOSAVE_IDLE_SECS: f64 = 10.0;
/// Pasting or duplicating more shapes than this shows a notice first.
const BIG_PASTE: usize = 1000;
/// Size in screen pixels of the badge on shapes that open another diagram (as the reference
/// on-shape icon, 12 x 12).
const LINK_BADGE: f32 = 12.0;
/// Elements that count as the same shape across diagrams when their names match.
const PACKAGE_LIKE: [&str; 3] = ["Package", "Model", "Subsystem"];
/// Elements never matched by name: their names are free text.
const NOT_LINKED: [&str; 4] = ["Note", "Comment", "Text", "Constraint"];

fn load_prefs() -> Prefs {
    config_dir()
        .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
        .and_then(|s| serde_json::from_str::<Prefs>(&s).ok())
        .map(Prefs::upgrade_layout)
        .unwrap_or_default()
}

fn save_prefs(p: &Prefs) {
    if let Some(d) = config_dir() {
        let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(p) {
            let _ = std::fs::write(d.join("settings.json"), s);
        }
    }
}

fn load_recent() -> Vec<PathBuf> {
    config_dir()
        .and_then(|d| std::fs::read_to_string(d.join("recent.json")).ok())
        .and_then(|s| serde_json::from_str::<Vec<PathBuf>>(&s).ok())
        .unwrap_or_default()
}

fn save_recent(list: &[PathBuf]) {
    if let Some(d) = config_dir() {
        let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(d.join("recent.json"), s);
        }
    }
}

// ---------------------------------------------------------------------------
// Find: a search over every diagram of the project
// ---------------------------------------------------------------------------

/// The most results listed at once; a longer list says how many more there are.
const FIND_LIMIT: usize = 300;

/// The choices in the PDF export window.
#[derive(Default)]
struct PdfExport {
    all: bool,
    page: pdf::PageSize,
}

/// The open search: what is typed, what it found, and which result is picked.
#[derive(Default)]
struct Find {
    query: String,
    /// What `hits` were found for; the search runs again only when the text or an option changes.
    searched: Option<FindQuery>,
    hits: Vec<FindHit>,
    /// How many results there are in all (`hits` stops at FIND_LIMIT).
    total: usize,
    picked: usize,
    /// Scroll the picked result into view (after the arrow keys moved it).
    reveal: bool,
    /// Match capitals exactly (off: any case, as in the reference app's Find).
    case: bool,
    /// Only whole words: the match may not touch another word character on either side.
    whole: bool,
}

/// What to look for and how: the text (lower-case unless matching case) and the options.
#[derive(Clone, Default, PartialEq, Debug)]
struct FindQuery {
    text: String,
    case: bool,
    whole: bool,
}

impl FindQuery {
    fn new(text: &str, case: bool, whole: bool) -> Self {
        let text = text.trim();
        FindQuery { text: if case { text.to_string() } else { text.to_lowercase() }, case, whole }
    }
    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

impl From<&str> for FindQuery {
    fn from(text: &str) -> Self {
        FindQuery::new(text, false, false)
    }
}

/// A character that belongs to a word for "Whole words": a letter, a digit or one of `@#$^_,
/// as the reference app's Find counts them.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || "`@#$^_".contains(c)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum FindTarget {
    Diagram,
    Node(u64),
    Edge(u64),
}

/// One search result: a shape, a connector or a whole diagram.
#[derive(Clone)]
struct FindHit {
    diagram: u64,
    target: FindTarget,
    /// The name shown: the shape's, the connector's or the diagram's.
    title: String,
    /// What it is ("Class", "Association", "Class diagram").
    kind: String,
    /// The element drawn as its icon.
    elem: String,
    /// Where the text was found when not in the name: ("attribute", "- title : String").
    hint: Option<(String, String)>,
    /// Lower is better: 0 the whole name, 1 its start, 2 the start of a word, 3 inside the
    /// name, 4 a connector's name, 5 a detail, 6 a description or an end label.
    rank: u8,
    /// Set on the first result of each group: the diagram's name and type, for the heading
    /// (diagrams found by their own name share one group, "Diagrams").
    heading: Option<(String, String)>,
    tint: Color32,
}

/// Where `q` first appears in `text`, as a byte range of `text`: any case unless `q.case`, and
/// with `q.whole` only where no word character touches it on either side.
fn match_range(text: &str, q: &FindQuery) -> Option<std::ops::Range<usize>> {
    if q.text.is_empty() || (q.case && text.len() < q.text.len()) {
        return None;
    }
    let whole = |hay: &str, r: &std::ops::Range<usize>| {
        !q.whole || !(hay[..r.start].chars().next_back().is_some_and(word_char) || hay[r.end..].chars().next().is_some_and(word_char))
    };
    if q.case {
        return text.match_indices(q.text.as_str()).map(|(i, m)| i..i + m.len()).find(|r| whole(text, r));
    }
    // Lower-case copy, remembering which character of `text` every byte came from.
    let mut lower = String::with_capacity(text.len());
    let mut from: Vec<usize> = Vec::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        for l in c.to_lowercase() {
            lower.push(l);
            from.resize(lower.len(), i);
        }
    }
    let r = lower.match_indices(q.text.as_str()).map(|(i, m)| i..i + m.len()).find(|r| whole(&lower, r))?;
    let last = from[r.end - 1];
    let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
    Some(from[r.start]..end)
}

/// How well a name matches: the whole name, its start, the start of a word, or somewhere inside.
fn name_rank(name: &str, r: &std::ops::Range<usize>) -> u8 {
    if r.start == 0 {
        return if r.end == name.len() { 0 } else { 1 };
    }
    let word_start = name[..r.start].chars().next_back().is_some_and(|c| !c.is_alphanumeric());
    if word_start { 2 } else { 3 }
}

/// One line around a match, short enough for a result row.
fn snippet(text: &str, r: &std::ops::Range<usize>) -> String {
    let mut start = 0;
    if text[..r.start].chars().count() > 30 {
        start = text[..r.start].char_indices().rev().nth(21).map_or(0, |(i, _)| i);
    }
    let cut: String = text[start..].chars().take(160).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if start > 0 { format!("…{}", cut.trim_start()) } else { cut }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Search every diagram for `query`: shape names first, then what hangs on a name (stereotype,
/// attributes and operations, details, description), connector names and end labels, and diagram
/// names. Results come grouped by diagram, the diagram with the best match first; with nothing
/// typed, every diagram is listed. Also returns how many there were before the list was cut.
fn find_in_project(project: &Project, cat: &Catalog, q: &FindQuery) -> (Vec<FindHit>, usize) {
    let mut labels: HashMap<&str, String> = HashMap::new();
    let mut groups: Vec<Vec<FindHit>> = vec![];
    // Diagrams found by their own name are listed together.
    let mut diagrams: Vec<FindHit> = vec![];
    for d in &project.diagrams {
        let kind = cat.diagram(&d.kind);
        let tint = family_colour(kind.map_or("", |k| k.family.as_str())).gamma_multiply(0.15);
        let mut hits: Vec<FindHit> = vec![];
        let diagram_rank = if q.is_empty() { Some(0) } else { match_range(&d.name, q).map(|r| name_rank(&d.name, &r)) };
        if let Some(rank) = diagram_rank {
            let elem = kind.and_then(|k| k.elements.iter().find(|e| !cat.spec(e).is_edge())).cloned().unwrap_or_default();
            diagrams.push(FindHit { diagram: d.id, target: FindTarget::Diagram, title: one_line(&d.name), kind: kind_sentence(&d.kind), elem, hint: None, rank, heading: None, tint });
        }
        if !q.is_empty() {
            for n in &d.nodes {
                let Some((rank, hint)) = node_match(n, q) else { continue };
                let kind = labels.entry(n.elem.as_str()).or_insert_with(|| cat.spec(&n.elem).label).clone();
                let title = if n.name.trim().is_empty() { format!("Unnamed {}", kind.to_lowercase()) } else { one_line(&n.name) };
                hits.push(FindHit { diagram: d.id, target: FindTarget::Node(n.id), title, kind, elem: n.elem.clone(), hint, rank, heading: None, tint });
            }
            for e in &d.edges {
                let fields = [(4, "", &e.name), (6, "start label", &e.from_label), (6, "end label", &e.to_label), (6, "description", &e.doc)];
                let Some((rank, what, text, r)) = fields.iter().find_map(|(rank, what, text)| match_range(text, q).map(|r| (*rank, *what, *text, r))) else { continue };
                let end = |id: u64| d.node(id).map(|n| one_line(&n.name)).filter(|s| !s.is_empty()).unwrap_or_else(|| "?".into());
                let between = format!("{} to {}", end(e.from), end(e.to));
                let hint = if what.is_empty() { (String::new(), between.clone()) } else { (what.to_string(), snippet(text, &r)) };
                let title = if e.name.trim().is_empty() { between } else { one_line(&e.name) };
                let kind = labels.entry(e.elem.as_str()).or_insert_with(|| cat.spec(&e.elem).label).clone();
                hits.push(FindHit { diagram: d.id, target: FindTarget::Edge(e.id), title, kind, elem: e.elem.clone(), hint: Some(hint), rank, heading: None, tint });
            }
        }
        if !hits.is_empty() {
            hits.sort_by_key(|h| h.rank);
            hits[0].heading = Some((d.name.clone(), kind_sentence(&d.kind)));
            groups.push(hits);
        }
    }
    if !diagrams.is_empty() {
        diagrams.sort_by_key(|h| h.rank);
        diagrams[0].heading = Some(("Diagrams".to_string(), String::new()));
        groups.push(diagrams);
    }
    groups.sort_by_key(|g| g[0].rank);
    let mut hits: Vec<FindHit> = groups.into_iter().flatten().collect();
    let total = hits.len();
    hits.truncate(FIND_LIMIT);
    (hits, total)
}

/// Whether a shape matches, how well, and where when it isn't in the name.
fn node_match(n: &Node, q: &FindQuery) -> Option<(u8, Option<(String, String)>)> {
    if let Some(r) = match_range(&n.name, q) {
        return Some((name_rank(&n.name, &r), None));
    }
    let hint = |what: &str, text: &str, r: &std::ops::Range<usize>| Some((what.to_string(), snippet(text, r)));
    if let Some(r) = match_range(&n.stereotype, q) {
        return Some((5, hint("stereotype", &n.stereotype, &r)));
    }
    // A class keeps its attributes above the "--" line and its operations below.
    let classy = matches!(n.elem.as_str(), "Class" | "Interface" | "Enumeration" | "DataType" | "Entity");
    let mut part = 0;
    for line in n.body.lines().map(str::trim) {
        if line == "--" {
            part += 1;
        } else if let Some(r) = match_range(line, q) {
            let what = match (classy, part) {
                (true, 0) => "attribute",
                (true, 1) => "operation",
                _ => "text",
            };
            return Some((5, hint(what, line, &r)));
        }
    }
    for (key, value) in &n.props {
        if let Some((line, r)) = value.lines().find_map(|l| match_range(l, q).map(|r| (l, r))) {
            return Some((5, hint(&key.to_lowercase(), line, &r)));
        }
    }
    let (line, r) = n.doc.lines().find_map(|l| match_range(l, q).map(|r| (l, r)))?;
    Some((6, hint("description", line, &r)))
}

/// One line of text with the part that matched the search marked in teal.
fn marked(text: &str, q: &FindQuery, size: f32, colour: Color32, dark: bool, max_width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap = egui::text::TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let plain = egui::TextFormat { font_id: FontId::proportional(size), color: colour, ..Default::default() };
    match match_range(text, q) {
        Some(r) => {
            let teal = accent();
            let lit = egui::TextFormat { color: teal, background: accent().gamma_multiply(if dark { 0.34 } else { 0.13 }), ..plain.clone() };
            job.append(&text[..r.start], 0.0, plain.clone());
            job.append(&text[r.clone()], 0.0, lit);
            job.append(&text[r.end..], 0.0, plain);
        }
        None => job.append(text, 0.0, plain),
    }
    job
}

/// A magnifying glass centred on `c`.
fn paint_magnifier(p: &egui::Painter, c: Pos2, scale: f32, stroke: Stroke) {
    p.circle_stroke(c + vec2(-1.5, -1.5) * scale, 4.6 * scale, stroke);
    p.line_segment([c + vec2(2.0, 2.0) * scale, c + vec2(6.0, 6.0) * scale], stroke);
}

/// A key drawn as a small cap, with what it does beside it.
fn key_hint(ui: &mut egui::Ui, key: &str, does: &str) {
    let dark = ui.visuals().dark_mode;
    // The font has no arrows, so those are drawn: which way each points.
    let arrow = match key {
        "↑" => Some(vec2(0.0, -1.0)),
        "↓" => Some(vec2(0.0, 1.0)),
        "←" => Some(vec2(-1.0, 0.0)),
        _ => None,
    };
    let galley = ui.painter().layout_no_wrap(if arrow.is_some() { String::new() } else { key.to_string() }, FontId::proportional(11.5), icon_ink(dark));
    let (cap, _) = ui.allocate_exact_size(vec2((galley.size().x + 12.0).max(22.0), 20.0), Sense::hover());
    let p = ui.painter();
    p.rect(cap, CornerRadius::same(5), canvas_fill(dark), Stroke::new(1.0, hairline(dark)), StrokeKind::Inside);
    if let Some(d) = arrow {
        let (c, side, w) = (cap.center(), vec2(d.y, d.x), Stroke::new(1.3, icon_ink(dark)));
        p.line_segment([c - d * 4.0, c + d * 4.0], w);
        p.add(egui::Shape::line(vec![c + d * 0.8 + side * 3.2, c + d * 4.0, c + d * 0.8 - side * 3.2], w));
    } else {
        p.galley(cap.center() - galley.size() / 2.0, galley, icon_ink(dark));
    }
    if does.is_empty() {
        ui.add_space(4.0);
    } else {
        ui.add_space(7.0);
        ui.label(RichText::new(does).size(12.0).color(muted(dark)));
        ui.add_space(14.0);
    }
}

impl App {
    /// Open the search with `query` typed in (Ctrl F opens it empty).
    pub fn open_find(&mut self, query: &str) {
        let busy = self.new_diagram.is_some() || self.rename_diagram.is_some() || self.big_paste.is_some() || self.pdf_export.is_some() || !matches!(self.confirm, Pending::None);
        if self.find.is_none() && !busy {
            self.find = Some(Find { query: query.to_string(), ..Default::default() });
        }
    }

    /// Go to a search result: open its diagram, select the shape or connector and centre the
    /// view on it. Alt ← returns to where the search started.
    fn open_find_hit(&mut self, hit: &FindHit) {
        let before = self.diagram().map(|d| d.id);
        match hit.target {
            FindTarget::Diagram => self.follow_to(hit.diagram, None),
            FindTarget::Node(id) => self.follow_to(hit.diagram, Some(id)),
            FindTarget::Edge(id) => {
                self.follow_link(hit.diagram);
                let ends = self.diagram().filter(|d| d.id == hit.diagram).and_then(|d| {
                    let e = d.edge(id)?;
                    Some(d.node(e.from)?.rect().union(d.node(e.to)?.rect()))
                });
                if let Some(r) = ends {
                    self.sel = vec![id];
                    let zoom = self.views.get(&hit.diagram).map_or(1.0, |v| v.1);
                    self.glide_to(self.canvas_rect.size() / 2.0 - r.center().to_vec2() * zoom, zoom, GLIDE_SECS);
                }
            }
        }
        let here = self.diagram().filter(|d| d.id == hit.diagram).map(|d| d.name.clone());
        if let (Some(name), true) = (here, before.is_some() && before != Some(hit.diagram)) {
            self.status = format!("Opened “{name}” · {} goes back", self.keys.text(Action::Back));
        }
    }

    /// The search: a field floating over the window with its results underneath, grouped by
    /// diagram. ↑ ↓ move, Enter opens, Esc closes.
    fn find_window(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.find.take() else { return };
        let dark = self.dark;
        let screen = ctx.content_rect();
        let mut close = false;
        let mut open: Option<usize> = None;

        // Everything behind dims a little; a click there closes the search.
        let shade = egui::Area::new(egui::Id::unique("find-shade")).fade_in(false).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, r) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(if dark { 120 } else { 56 }));
            close |= r.clicked();
        });
        self.fade_in(ctx, "find-shade", shade.response.layer_id);

        // The keys that steer the list never reach the text field.
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        close |= key(Key::Escape);
        let enter = key(Key::Enter);
        f.case ^= ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::C));
        f.whole ^= ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::W));
        let step = key(Key::ArrowDown) as i32 - key(Key::ArrowUp) as i32 + 8 * (key(Key::PageDown) as i32 - key(Key::PageUp) as i32);

        let q = FindQuery::new(&f.query, f.case, f.whole);
        if f.searched.as_ref() != Some(&q) {
            (f.hits, f.total) = find_in_project(&self.project, &self.cat, &q);
            f.searched = Some(q.clone());
            f.picked = 0;
            f.reveal = true;
        }
        if step != 0 && !f.hits.is_empty() {
            f.picked = (f.picked as i32 + step).clamp(0, f.hits.len() as i32 - 1) as usize;
            f.reveal = true;
        }
        if enter && f.picked < f.hits.len() {
            open = Some(f.picked);
        }

        let width = 640.0_f32.min(screen.width() - 32.0);
        let top = screen.top() + (screen.height() * 0.13).clamp(56.0, 120.0);
        let list_height = (screen.bottom() - top - 150.0).clamp(120.0, 456.0);
        let pal = self.palette();
        let shadow = egui::Shadow { offset: [0, 16], blur: 48, spread: 0, color: Color32::from_black_alpha(if dark { 150 } else { 50 }) };
        let frame = egui::Frame::new().fill(panel_fill(dark)).stroke(Stroke::new(1.0, hairline(dark))).corner_radius(12).shadow(shadow);
        let shown = egui::Area::new(egui::Id::unique("find")).fade_in(false).order(egui::Order::Foreground).fixed_pos(pos2(screen.center().x - width / 2.0, top)).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let rule = |ui: &mut egui::Ui| {
                    let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                    ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, hairline(dark)));
                };

                // The field: a magnifying glass, the text, and how much was found.
                ui.allocate_ui_with_layout(vec2(width, 54.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_space(18.0);
                    let (glass, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    paint_magnifier(ui.painter(), glass.center(), 1.15, Stroke::new(1.6, muted(dark)));
                    ui.add_space(10.0);
                    let count = match (q.is_empty(), f.total) {
                        (true, 1) => "1 diagram".to_string(),
                        (true, n) => format!("{n} diagrams"),
                        (false, 0) => String::new(),
                        (false, 1) => "1 result".to_string(),
                        (false, n) => format!("{n} results"),
                    };
                    let field = egui::TextEdit::singleline(&mut f.query)
                        .hint_text(RichText::new("Search shapes, details and diagrams").color(muted(dark).gamma_multiply(0.8)))
                        .font(FontId::proportional(17.0))
                        .text_color(ink(dark))
                        .frame(egui::Frame::NONE)
                        .margin(Vec2::ZERO)
                        .desired_width(width - 48.0 - 230.0);
                    // Placed by hand: a bare field in a centred row sits a little too high.
                    let field = ui.allocate_ui_with_layout(vec2(width - 48.0 - 230.0, 54.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.add_space(17.0);
                        ui.add(field)
                    });
                    let field = field.inner;
                    if !field.has_focus() {
                        field.request_focus();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(14.0);
                        ui.spacing_mut().item_spacing.x = 4.0;
                        // Search options as small toggles, teal while on.
                        let chip = |ui: &mut egui::Ui, on: &mut bool, text: &str, tip: &str| {
                            let colour = if *on { accent() } else { muted(dark) };
                            let b = egui::Button::new(RichText::new(text).size(12.0).color(colour))
                                .fill(if *on { accent().gamma_multiply(if dark { 0.3 } else { 0.12 }) } else { Color32::TRANSPARENT })
                                .stroke(Stroke::new(1.0, if *on { accent().gamma_multiply(0.5) } else { hairline(dark) }))
                                .corner_radius(6)
                                .min_size(vec2(0.0, 24.0));
                            if ui.add(b).on_hover_text(tip).clicked() {
                                *on = !*on;
                            }
                        };
                        chip(ui, &mut f.whole, "Whole words", "Match whole words only (Alt W)");
                        chip(ui, &mut f.case, "Aa", "Case sensitive (Alt C)");
                        ui.add_space(8.0);
                        ui.label(RichText::new(count).size(12.5).color(muted(dark)));
                    });
                });
                rule(ui);

                egui::ScrollArea::vertical().id_salt("find-results").max_height(list_height).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(width);
                    if f.hits.is_empty() {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(format!("Nothing matches “{}”", f.query.trim())).size(14.5).color(ink(dark)));
                            ui.add_space(6.0);
                            ui.label(RichText::new("Names, attributes and operations, details, descriptions and connector labels are searched.").size(12.5).color(muted(dark)));
                        });
                        ui.add_space(32.0);
                        return;
                    }
                    ui.add_space(6.0);
                    // The pointer picks a row only when it moves, so it never fights the arrow keys.
                    let moved = self.screenshot_path.is_none() && ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                    let grey = muted(dark);
                    for (i, hit) in f.hits.iter().enumerate() {
                        if let Some((name, kind)) = hit.heading.clone() {
                            let (row, _) = ui.allocate_exact_size(vec2(width, if i == 0 { 26.0 } else { 36.0 }), Sense::hover());
                            if ui.is_rect_visible(row) {
                                let y = row.bottom() - 13.0;
                                let p = ui.painter();
                                let kind = p.layout_no_wrap(kind, FontId::proportional(11.5), grey.gamma_multiply(0.85));
                                let mut job = egui::text::LayoutJob::default();
                                job.wrap = egui::text::TextWrapping { max_width: width - 52.0 - kind.size().x, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                                job.append(&one_line(&name).to_uppercase(), 0.0, egui::TextFormat { font_id: FontId::proportional(11.0), color: grey, extra_letter_spacing: 0.9, ..Default::default() });
                                let name = p.layout_job(job);
                                p.galley(pos2(row.left() + 18.0, y - name.size().y / 2.0), name, grey);
                                p.galley(pos2(row.right() - 18.0 - kind.size().x, y - kind.size().y / 2.0), kind, grey);
                            }
                        }
                        let tall = hit.hint.is_some();
                        let (row, r) = ui.allocate_exact_size(vec2(width, if tall { 50.0 } else { 38.0 }), Sense::click());
                        if r.hovered() && moved && f.picked != i {
                            f.picked = i;
                        }
                        if r.clicked() {
                            open = Some(i);
                        }
                        if f.reveal && f.picked == i {
                            ui.scroll_to_rect(row.expand2(vec2(0.0, 40.0)), None);
                        }
                        if !ui.is_rect_visible(row) {
                            continue;
                        }
                        let p = ui.painter();
                        let inner = row.shrink2(vec2(6.0, 1.0));
                        if f.picked == i {
                            p.rect_filled(inner, CornerRadius::same(7), row_fill(dark));
                        }
                        let tile = Rect::from_center_size(pos2(inner.left() + 12.0 + 17.0, inner.center().y), vec2(34.0, 28.0));
                        p.rect_filled(tile, CornerRadius::same(6), hit.tint);
                        if !hit.elem.is_empty() {
                            paint_icon(p, &self.cat.spec(&hit.elem), tile.shrink2(vec2(6.0, 6.0)), &pal, None);
                        }
                        let x = tile.right() + 12.0;
                        let kind = p.layout_no_wrap(hit.kind.clone(), FontId::proportional(12.0), grey);
                        let room = inner.right() - 14.0 - kind.size().x - 16.0 - x;
                        p.galley(pos2(inner.right() - 14.0 - kind.size().x, inner.center().y - kind.size().y / 2.0), kind, grey);
                        let title = p.layout_job(marked(&hit.title, &q, 14.5, ink(dark), dark, room));
                        let y = if tall { inner.top() + 15.0 } else { inner.center().y };
                        p.galley(pos2(x, y - title.size().y / 2.0), title, ink(dark));
                        if let Some((what, text)) = &hit.hint {
                            let y = inner.top() + 34.0;
                            let mut x = x;
                            if !what.is_empty() {
                                let lead = p.layout_no_wrap(format!("in {what}:  "), FontId::proportional(12.0), grey.gamma_multiply(0.85));
                                let w = lead.size().x;
                                p.galley(pos2(x, y - lead.size().y / 2.0), lead, grey);
                                x += w;
                            }
                            let found = p.layout_job(marked(text, &q, 12.0, grey, dark, (inner.right() - 14.0 - x).max(40.0)));
                            p.galley(pos2(x, y - found.size().y / 2.0), found, grey);
                        }
                    }
                    ui.add_space(6.0);
                });
                f.reveal = false;

                rule(ui);
                ui.allocate_ui_with_layout(vec2(width, 38.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_space(16.0);
                    key_hint(ui, "↑", "");
                    key_hint(ui, "↓", "Move");
                    key_hint(ui, "Enter", "Open");
                    key_hint(ui, "Esc", "Close");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        if f.total > f.hits.len() {
                            ui.add_space(14.0);
                            ui.label(RichText::new(format!("Showing the first {} · type more to narrow down", f.hits.len())).size(12.0).color(muted(dark)));
                        } else {
                            // Laid out from the right: the words, then the two keys before them.
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add_space((ui.available_width() - 132.0).max(0.0));
                                key_hint(ui, "Alt", "");
                                key_hint(ui, "←", "Go back");
                            });
                        }
                    });
                });
            });
        });
        self.fade_in(ctx, "find", shown.response.layer_id);

        if let Some(hit) = open.and_then(|i| f.hits.get(i)).cloned() {
            self.open_find_hit(&hit);
        } else if !close {
            self.find = Some(f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings saved before the icon-rail layout show the properties bar again; settings saved
    /// with it keep the bar hidden if it was.
    #[test]
    fn older_layout_shows_the_properties_again() {
        let old: Prefs = serde_json::from_str(r#"{"hide_right": true, "hide_left": true}"#).unwrap();
        assert_eq!(old.layout, 0);
        let old = old.upgrade_layout();
        assert!(!old.hide_right, "the properties bar is shown again");
        assert!(old.hide_left, "the left bar keeps its choice");
        assert_eq!(old.layout, LAYOUT_VERSION);
        let now: Prefs = serde_json::from_str(&serde_json::to_string(&Prefs { hide_right: true, ..Prefs::default() }).unwrap()).unwrap();
        assert!(now.upgrade_layout().hide_right, "a current file keeps the bar hidden");
    }

    /// Where the bars are is remembered: the properties' side and both bars' hidden state go
    /// through the settings file and back; a file from before the layout or the looks existed
    /// loads with the bars shown, the properties at the right and the Mono look.
    #[test]
    fn layout_is_remembered() {
        let mut app = App::new(None, None);
        (app.props_side, app.hide_left, app.hide_right) = (PropsSide::Left, true, true);
        let saved = serde_json::to_string(&app.current_prefs()).unwrap();
        let mut again = App::new(None, None);
        assert!(again.props_side == PropsSide::Right && !again.hide_left && !again.hide_right);
        again.set_prefs(serde_json::from_str(&saved).unwrap());
        assert!(again.props_side == PropsSide::Left && again.hide_left && again.hide_right);

        let old: Prefs = serde_json::from_str(r#"{"dark":true}"#).unwrap();
        assert!(old.dark && old.side() == PropsSide::Right && !old.hide_left && !old.hide_right);
        assert!(old.look == theme::Look::Mono);
        let soft: Prefs = serde_json::from_str(r#"{"look":"Soft"}"#).unwrap();
        assert!(soft.look == theme::Look::Soft);
    }

    /// The bars' sizes and the properties' place at the bottom go through the settings file and
    /// back; a file from before they existed gets the usual sizes, and its "properties at the
    /// left" still puts them there; sizes out of range are brought back within it.
    #[test]
    fn bar_sizes_and_side_are_remembered() {
        let mut app = App::new(None, None);
        (app.props_side, app.left_width, app.props_width, app.props_height) = (PropsSide::Bottom, 300.0, 360.0, 180.0);
        let saved = serde_json::to_string(&app.current_prefs()).unwrap();
        assert!(saved.contains(r#""props_side":"bottom""#) && !saved.contains("props_left"), "{saved}");
        let mut again = App::new(None, None);
        again.set_prefs(serde_json::from_str(&saved).unwrap());
        assert_eq!((again.props_side, again.left_width, again.props_width, again.props_height), (PropsSide::Bottom, 300.0, 360.0, 180.0));

        let old: Prefs = serde_json::from_str(r#"{"props_left": true, "hide_left": false}"#).unwrap();
        assert_eq!(old.side(), PropsSide::Left);
        assert_eq!((old.left_width, old.props_width, old.props_height), (chrome::PANEL, chrome::PROPS, chrome::PROPS_HEIGHT));
        again.set_prefs(old.upgrade_layout());
        assert_eq!(again.props_side, PropsSide::Left);
        assert_eq!(again.left_width, chrome::PANEL);
        // A current file's own choice wins over a left-over of the old key.
        let both: Prefs = serde_json::from_str(r#"{"props_left": true, "props_side": "bottom"}"#).unwrap();
        assert_eq!(both.side(), PropsSide::Bottom);
        let right: Prefs = serde_json::from_str(r#"{"props_left": false}"#).unwrap();
        assert_eq!(right.side(), PropsSide::Right);

        let wild: Prefs = serde_json::from_str(r#"{"left_width": 5000.0, "props_width": -3.0, "props_height": 1e9}"#).unwrap();
        again.set_prefs(wild);
        assert_eq!(chrome::ensure_size(PropsSide::Bottom, 300.0, 150.0), (300.0, chrome::PROPS_HEIGHT));
        assert_eq!(chrome::ensure_size(PropsSide::Bottom, 300.0, 400.0), (300.0, 400.0));
        assert_eq!(chrome::ensure_size(PropsSide::Right, 230.0, 150.0), (chrome::PROPS, 150.0));
        assert_eq!(chrome::ensure_size(PropsSide::Left, 480.0, 150.0), (480.0, 150.0));
        let (w, p, h) = chrome::bar_sizes(5000.0, -3.0, 1e9);
        assert_eq!((again.left_width, again.props_width, again.props_height), (w, p, h));
        assert!(w < 5000.0 && p > 0.0 && h < 1e9);
        assert_eq!(chrome::bar_sizes(f32::NAN, 250.0, 200.0), (chrome::PANEL, 250.0, 200.0));
    }

    /// A new selection opens the properties even when they were hidden; hiding them again
    /// with the same selection keeps them hidden.
    #[test]
    fn selecting_opens_the_properties() {
        let mut app = App::new(None, None);
        app.hide_right = true;
        app.open_props_for_selection();
        assert!(app.hide_right);
        app.sel = vec![1];
        app.open_props_for_selection();
        assert!(!app.hide_right);
        app.hide_right = true;
        app.open_props_for_selection();
        assert!(app.hide_right);
    }


    /// Find looks through names and what hangs on them, best matches first, and opening a
    /// result goes to its diagram with the shape selected.
    #[test]
    fn find_searches_names_and_details_and_opens_the_result() {
        let mut app = App::new(None, None);
        let (hits, total) = find_in_project(&app.project, &app.cat, &"bOOk".into());
        assert_eq!(total, hits.len());
        assert_eq!(hits[0].title, "Book", "the exact name comes first");
        assert_eq!(hits[0].rank, 0);
        assert!(hits[0].heading.is_some() && hits[0].hint.is_none());
        assert!(matches!(hits[0].target, FindTarget::Node(_)));
        // Results of one diagram stay together.
        let mut seen: Vec<u64> = hits.iter().map(|h| h.diagram).collect();
        seen.dedup();
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(seen.len(), sorted.len());

        // Text that is only in a detail of a shape finds that shape, and says where.
        let last = app.project.diagrams.len() - 1;
        assert_ne!(app.current, last);
        let (diagram, shape) = (app.project.diagrams[last].id, app.project.diagrams[last].nodes[0].id);
        app.project.diagrams[last].nodes[0].set_prop("Author", "Zebediah Quince".into());
        app.project.diagrams[last].nodes[0].doc = "First line\nKept by the night porter".into();
        let (hits, _) = find_in_project(&app.project, &app.cat, &"quince".into());
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].diagram, hits[0].target), (diagram, FindTarget::Node(shape)));
        assert_eq!(hits[0].hint, Some(("author".to_string(), "Zebediah Quince".to_string())));
        let (porter, _) = find_in_project(&app.project, &app.cat, &"NIGHT PORTER".into());
        assert_eq!(porter[0].hint.as_ref().unwrap().0, "description");
        assert!(find_in_project(&app.project, &app.cat, &"no such thing anywhere".into()).0.is_empty());
        // With nothing typed every diagram is offered.
        assert_eq!(find_in_project(&app.project, &app.cat, &" ".into()).0.len(), app.project.diagrams.len());

        let here = app.diagram().unwrap().id;
        app.open_find("quince");
        assert!(app.find.is_some());
        app.open_find_hit(&hits[0]);
        assert_eq!(app.diagram().unwrap().id, diagram);
        assert_eq!(app.sel, vec![shape]);
        assert_eq!(app.back, vec![here], "Back returns to where the search started");

        assert_eq!(match_range("Größe der Bücher", &"bü".into()), Some(12..15));
        assert_eq!(match_range("İstanbul", &"stan".into()), Some(2..6));
        // Match case and whole words, with the reference app's word characters.
        assert_eq!(match_range("Book bookCase", &FindQuery::new("book", true, false)), Some(5..9));
        assert_eq!(match_range("Book", &FindQuery::new("book", true, false)), None);
        assert_eq!(match_range("bookCase Book", &FindQuery::new("book", false, true)), Some(9..13));
        assert_eq!(match_range("my_book @book book", &FindQuery::new("book", false, true)), Some(14..18));
        assert_eq!(match_range("(book)", &FindQuery::new("book", false, true)), Some(1..5));
    }

    fn sheet(name: &str) -> serde_json::Value {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/mechanics.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["values"].as_array().unwrap().iter().find(|x| x["name"] == name).unwrap()["value"].clone()
    }

    /// The constants the editor runs with are the ones written in mechanics.json.
    #[test]
    fn constants_match_the_mechanics_sheet() {
        // The sheet is kept beside the source only on the build machine.
        if !std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/mechanics.json")).exists() {
            return;
        }
        assert_eq!(sheet("grid_size").as_f64().unwrap() as f32, GRID);
        assert_eq!(sheet("layout_gap_x").as_f64().unwrap() as f32, crate::layout::NODE_DISTANCE);
        assert_eq!(sheet("layout_gap_y").as_f64().unwrap() as f32, crate::layout::LAYER_DISTANCE);
        assert_eq!(sheet("paste_offset").as_f64().unwrap() as f32, PASTE_STEP);
        assert_eq!(sheet("undo_limit").as_u64().unwrap() as usize, UNDO_LIMIT);
        assert_eq!(sheet("recent_files_limit").as_u64().unwrap() as usize, RECENT_LIMIT);
        assert_eq!(sheet("zoom_min").as_f64().unwrap() as f32, ZOOM_MIN);
        assert_eq!(sheet("zoom_max").as_f64().unwrap() as f32, ZOOM_MAX);
        assert_eq!(sheet("zoom_step").as_f64().unwrap() as f32, ZOOM_STEP);
        assert_eq!(sheet("wheel_zoom_step").as_f64().unwrap() as f32, ZOOM_STEP);
        assert_eq!(sheet("zoom_round_decimals").as_f64().unwrap(), 2.0);
        assert_eq!(sheet("title_update_on_change_only").as_bool(), Some(true));
        assert_eq!(whole_percent(1.234), 1.23);
        assert_eq!(whole_percent(0.968 + ZOOM_STEP), 1.07);
        assert_eq!(sheet("wheel_scroll_px").as_f64().unwrap() as f32, WHEEL_LINE_PX);
        for s in sheet("ui_scale_steps").as_str().unwrap().split('|') {
            assert!(UI_SCALES.contains(&s.parse::<f32>().unwrap()), "interface size {s} is offered");
        }
        let cat = Catalog::load();
        assert_eq!(sheet("diagram_types").as_u64().unwrap() as usize, cat.diagrams.len());
        assert_eq!(cat.spec("Class").size, vec2(80.0, 40.0));
        let event: Vec<f32> = sheet("event_default_size").as_str().unwrap().split('x').map(|v| v.parse().unwrap()).collect();
        for e in ["BPStartEvent", "BPIntermediateEvent", "BPEndEvent"] {
            assert_eq!(cat.spec(e).size, vec2(event[0], event[1]), "{e}");
        }
        assert!(!sheet("snap_to_grid_default").as_bool().unwrap() && !sheet("show_grid_default").as_bool().unwrap());
        // Use case details follow the reference template, in order, with its choice lists.
        let list = |k: &str| sheet(k).as_str().unwrap().split('|').map(String::from).collect::<Vec<_>>();
        let detail = |k: &str| match model::USE_CASE_DETAILS.iter().find(|(n, _)| *n == k).map(|(_, kind)| kind) {
            Some(model::DetailKind::Choice(c)) => c.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            _ => panic!("{k} is not a choice"),
        };
        assert_eq!(detail("Level"), list("use_case_level_choices"));
        assert_eq!(detail("Complexity"), list("use_case_complexity_choices"));
        assert_eq!(detail("Use Case Status"), list("use_case_status_choices"));
        assert_eq!(detail("Implementation Status"), list("use_case_implementation_status_choices"));
        let order: Vec<String> = model::USE_CASE_DETAILS.iter().skip(2).map(|(n, _)| n.to_string()).collect();
        assert_eq!(order, list("use_case_detail_order"));
        for k in list("use_case_multiline_details") {
            assert!(model::USE_CASE_DETAILS.iter().any(|(n, kind)| *n == k && matches!(kind, model::DetailKind::Lines)), "{k}");
        }
    }

    /// A connector's ends always touch its shapes, even when its saved route points elsewhere, and
    /// its texts can be picked up on their own (moved ones stay tied to their connector).
    #[test]
    fn connector_ends_touch_shapes_and_texts_can_be_picked() {
        let mut app = App::new(None, None);
        let cat = Catalog::load();
        let d = app.diagram_mut().unwrap();
        let ei = d.edges.iter().position(|e| e.from != e.to).unwrap();
        d.edges[ei].name = "hello".into();
        d.edges[ei].route = vec![[-200.0, -200.0], [600.0, 600.0]];
        let d = app.diagram().unwrap();
        let e = &d.edges[ei];
        let path = render::edge_path(d, e, &cat).unwrap();
        for (p, id) in [(path[0], e.from), (path[path.len() - 1], e.to)] {
            let r = d.node(id).unwrap().rect();
            assert!(r.expand(0.5).contains(p) && !r.shrink(1.0).contains(p), "{p:?} is not on {r:?}");
        }
        let label = render::edge_labels(d, e, &cat).into_iter().find(|l| l.slot == 0).unwrap();
        let (id, home) = (e.id, label.home);
        assert!(app.hit(label.rect().center()) == Hit::Label(id, 0));
        // Moving the text keeps its home on the connector.
        app.diagram_mut().unwrap().edge_mut(id).unwrap().label_offsets[0] = [40.0, 30.0];
        let d = app.diagram().unwrap();
        let moved = render::edge_labels(d, d.edge(id).unwrap(), &cat).into_iter().find(|l| l.slot == 0).unwrap();
        assert_eq!(moved.home, home);
        assert_eq!(moved.pos - label.pos, vec2(40.0, 30.0));
    }

    /// Dragging a selected connector's end dot onto another shape reconnects it there; the end
    /// still lands on that shape's outline, and the dot is what the pointer picks up.
    #[test]
    fn connector_end_moves_to_another_shape() {
        let mut app = App::new(None, None);
        let cat = Catalog::load();
        let d = app.diagram().unwrap();
        let e = d.edges.iter().find(|e| e.from != e.to).unwrap();
        let (id, from) = (e.id, e.from);
        let other = d.nodes.iter().find(|n| n.id != e.from && n.id != e.to && !shapes::is_container(cat.spec(&n.elem).shape())).unwrap();
        let (target, r) = (other.id, other.rect());
        let tip = *render::edge_path(d, e, &cat).unwrap().last().unwrap();
        app.sel = vec![id];
        app.canvas_rect = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        assert!(app.hit(tip) == Hit::End(id, 1));
        let drop = r.center() + vec2(r.width() * 0.3, 0.0);
        app.move_edge_end(id, 1, drop, target);
        let d = app.diagram().unwrap();
        let e = d.edge(id).unwrap();
        assert_eq!((e.from, e.to), (from, target));
        let path = render::edge_path(d, e, &cat).unwrap();
        let p = *path.last().unwrap();
        assert!(r.expand(0.5).contains(p) && !r.shrink(1.0).contains(p), "{p:?} is not on {r:?}");
        assert!(p.x > r.center().x, "the end goes toward where it was dropped");
    }

    /// Selecting a shape opens its properties without the panel growing a little every frame.
    #[test]
    fn properties_panel_keeps_its_width() {
        let mut app = App::new(None, None);
        let id = app.diagram().unwrap().nodes.iter().find(|n| n.elem == "InterfaceClass").or(app.diagram().unwrap().nodes.first()).unwrap().id;
        let ctx = egui::Context::default();
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))), ..Default::default() };
        let (mut widths, mut lefts) = (vec![], vec![]);
        for frame in 0..40 {
            // Narrow window: the panel opens when a shape is clicked.
            if frame == 3 {
                app.sel = vec![id];
            }
            let mut root = egui::Id::NULL;
            ctx.run_ui(input(), |ui| {
                root = ui.scope_id();
                app.draw(ui)
            })
            .textures_delta
            .clear();
            let w = |name: &str| egui::containers::panel::PanelState::load(&ctx, root.with_salt(egui::IdSalt::new(name))).map(|s| s.outer_rect.width()).unwrap_or(0.0);
            widths.push(w("right"));
            lefts.push(w("left"));
        }
        assert!(widths[5] > 0.0, "the panel was drawn");
        assert_eq!(widths[5], widths[39], "panel width drifted: {widths:?}");
        assert_eq!(lefts[1], lefts[39], "left panel width drifted: {lefts:?}");
    }

    /// Undo keeps at most UNDO_LIMIT steps, and new shapes land on the grid.
    #[test]
    fn undo_limit_and_snapping_behave() {
        let mut app = App::new(None, None);
        assert!(!app.snap && !app.show_grid, "snapping and the grid start off");
        app.snap = true;
        for i in 0..(UNDO_LIMIT + 15) {
            app.add_node("Class", pos2(13.0 + i as f32, 27.0));
        }
        assert_eq!(app.undo.len(), UNDO_LIMIT);
        let n = app.diagram().unwrap().nodes.last().unwrap();
        assert_eq!(n.rect[0] % GRID, 0.0);
        assert_eq!(n.rect[1] % GRID, 0.0);
        // A new class starts at the reference 80x40 and grows to fit its text.
        assert!(n.rect[2] >= 80.0 && n.rect[3] >= render::min_height(n, &app.cat.spec("Class")));
        let before = app.diagram().unwrap().nodes.len();
        app.do_undo();
        assert_eq!(app.diagram().unwrap().nodes.len(), before - 1);
    }

    /// A package opens its linked diagram, Back returns, and deleting the target clears the link.
    #[test]
    fn shapes_open_linked_diagrams() {
        let mut app = App::new(None, None);
        assert!(app.show_diagram("Library system – packages"));
        let pkgs = app.diagram().unwrap().id;
        let domain = app.diagram().unwrap().nodes.iter().find(|n| n.name == "Domain model").unwrap().clone();
        app.follow_link(domain.link.expect("the sample package links to the class diagram"));
        assert_eq!(app.diagram().unwrap().name, "Library system – classes");
        app.go_back();
        assert_eq!(app.diagram().unwrap().id, pkgs);
        // A new linked diagram takes the shape's name and the kind its element suggests.
        app.update_node(domain.id, |n| n.link = None);
        app.new_linked_diagram(domain.id);
        assert_eq!((app.diagram().unwrap().name.as_str(), app.diagram().unwrap().kind.as_str()), ("Domain model", "Class Diagram"));
        assert_eq!(app.back, vec![pkgs]);
    }

    /// A package opens the class diagram at the package of the same name, with no link set.
    #[test]
    fn same_named_shapes_lead_to_each_other() {
        let mut app = App::new(None, None);
        assert!(app.show_diagram("Library system – packages"));
        let pkgs = app.diagram().unwrap().id;
        let pkg = app.diagram().unwrap().nodes.iter().find(|n| n.elem == "Package").unwrap().clone();
        app.update_node(pkg.id, |n| n.link = None);
        assert!(!app.open_shape(pkg.id), "no other diagram has this package yet");
        assert!(app.show_diagram("Library system – classes"));
        let classes = app.diagram().unwrap().id;
        let folder = app.diagram_mut().unwrap().nodes.iter_mut().find(|n| n.elem == "Class").unwrap();
        (folder.elem, folder.name) = ("Package".into(), format!("  {}  ", pkg.name.to_uppercase()));
        let folder = folder.id;
        assert!(app.show_diagram("Library system – packages"));
        assert!(app.open_shape(pkg.id));
        assert_eq!((app.diagram().unwrap().id, app.sel.clone()), (classes, vec![folder]));
        assert_eq!(app.back, vec![pkgs]);
    }

    /// Pasting more than BIG_PASTE shapes shows a notice until "Don't show again" is ticked.
    #[test]
    fn big_paste_shows_a_notice() {
        let mut app = App::new(None, None);
        let node = app.diagram().unwrap().nodes[0].clone();
        app.clipboard = (vec![node.clone(); BIG_PASTE], vec![]);
        app.paste();
        assert!(app.big_paste.is_none(), "exactly BIG_PASTE shapes need no notice");
        app.clipboard = (vec![node; BIG_PASTE + 1], vec![]);
        app.paste();
        assert_eq!(app.big_paste, Some(("Paste", BIG_PASTE + 1)));
        (app.big_paste, app.big_paste_quiet) = (None, true);
        app.paste();
        assert!(app.big_paste.is_none());
    }
}

/// How a shape is matched across diagrams: its kind of element (package-like ones as one kind)
/// and its name ignoring case. None for unnamed shapes and free-text ones such as notes.
fn match_key(n: &Node) -> Option<(String, String)> {
    let name = n.name.trim().to_lowercase();
    if name.is_empty() || NOT_LINKED.contains(&n.elem.as_str()) {
        return None;
    }
    let kind = if PACKAGE_LIKE.contains(&n.elem.as_str()) { "Package" } else { n.elem.as_str() };
    Some((kind.to_string(), name))
}

/// Whole-name match with `*` and `?`, ignoring case: `?` is any one character, `*` any run,
/// and the name must match from end to end.
fn name_matches(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp + 1;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod name_tests {
    use super::name_matches;

    #[test]
    fn diagram_names_match_like_the_reference() {
        assert!(name_matches("Checkout process", "checkout PROCESS"));
        assert!(!name_matches("Checkout", "Checkout process"));
        assert!(name_matches("Online shop*", "Online shop – classes"));
        assert!(name_matches("*use cases", "Shopper use cases"));
        assert!(name_matches("Shop?er*", "Shopper use cases"));
        assert!(!name_matches("Shop?er", "Shopper use cases"));
    }
}
