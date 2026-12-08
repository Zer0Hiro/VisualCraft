//! The editor window: diagram list and palette on the left, canvas in the middle,
//! properties on the right.

use crate::catalog::{Catalog, ElementSpec, Kind, Shape};
use crate::model::{self, Diagram, Edge, Node, Project, FILE_EXTENSION};
use crate::interop;
use crate::layout;
use crate::render::{self, Palette, View};
use crate::shapes;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Key,
    Modifiers, PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const GRID: f32 = 10.0;
pub const UNDO_LIMIT: usize = 30;
pub const RECENT_LIMIT: usize = 10;
/// Each paste lands this much further along than the last (decompiled v.did.ama).
pub const PASTE_STEP: f32 = 10.0;
const ZOOM_MIN: f32 = 0.1;
const ZOOM_MAX: f32 = 100.0;
/// Zoom In / Zoom Out add or subtract this (v.dft.v / v.dft.w, v.boo.p.b/c).
const ZOOM_STEP: f32 = 0.1;
/// Pixels a mouse-wheel notch scrolls: the original scrolls getScrollAmount() * rotation * 10
/// (v.ceq.lv.a(MouseWheelEvent, JScrollBar, JScrollBar) bytecode 82-94), with Java's usual
/// scroll amount of 3.
pub const WHEEL_LINE_PX: f32 = 30.0;
/// A deep royal blue, as in the cards design the person picked.
const ACCENT: Color32 = Color32::from_rgb(29, 43, 226);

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
    /// Write the whole project there as a Visual Paradigm project.
    Vpp,
    Png,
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
    show_props: bool,
    show_grid: bool,
    snap: bool,
    status: String,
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
    frames: u64,
    screenshot_path: Option<PathBuf>,
    capture: Option<(Capture, u32)>,
    captured: Arc<Mutex<Option<Arc<ColorImage>>>>,
    hide_selection: bool,
    style_applied: Option<bool>,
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
    /// The settings as last saved, to notice changes.
    prefs: Prefs,
}

impl App {
    pub fn new(screenshot_path: Option<PathBuf>, open: Option<PathBuf>) -> Self {
        let cat = Catalog::load();
        let project = crate::sample::sample_project(&cat);
        let status = "Welcome! Pick a diagram on the left, or create one with + New.".to_string();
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
            show_props: false,
            show_grid: false,
            snap: false,
            status,
            editing: None,
            clipboard: (vec![], vec![]),
            recent: load_recent(),
            last_connector: HashMap::new(),
            canvas_rect: Rect::NOTHING,
            auto_fit: None,
            context_hit: Hit::None,
            confirm: Pending::None,
            frames: 0,
            screenshot_path,
            capture: None,
            captured: Arc::new(Mutex::new(None)),
            hide_selection: false,
            style_applied: None,
            file_window: None,
            close_now: false,
            scroll_zooms: false,
            pinch: None,
            new_detail: String::new(),
            settings_open: false,
            prefs: Prefs::default(),
        };
        // Your settings from last time; pictures for checks and tests use the defaults.
        if !cfg!(test) && app.screenshot_path.is_none() {
            app.set_prefs(load_prefs());
        }
        app.prefs = app.current_prefs();
        if let Some(p) = open {
            app.run_pending(Pending::Open(Some(p)));
        }
        app
    }

    // ----- settings ------------------------------------------------------

    fn current_prefs(&self) -> Prefs {
        Prefs { dark: self.dark, show_grid: self.show_grid, snap: self.snap, show_props: self.show_props, scroll_zooms: self.scroll_zooms }
    }

    fn set_prefs(&mut self, p: Prefs) {
        (self.dark, self.show_grid, self.snap, self.show_props, self.scroll_zooms) = (p.dark, p.show_grid, p.snap, p.show_props, p.scroll_zooms);
    }

    /// The Settings window. Changes apply at once and are remembered for next time.
    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        egui::Window::new("Settings").open(&mut open).collapsible(false).resizable(false).default_width(340.0).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label(RichText::new("APPEARANCE").small().strong().weak());
            ui.horizontal(|ui| {
                ui.label("Theme");
                ui.add_space(12.0);
                for (dark, label) in [(false, "Light"), (true, "Dark")] {
                    let on = self.dark == dark;
                    if ui.add(egui::Button::selectable(on, RichText::new(label).color(if on { Color32::WHITE } else { ui.visuals().text_color() })).corner_radius(CornerRadius::same(12))).clicked() {
                        self.dark = dark;
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("CANVAS").small().strong().weak());
            ui.checkbox(&mut self.show_grid, "Show grid");
            ui.checkbox(&mut self.snap, "Snap to grid");
            ui.checkbox(&mut self.show_props, "Always show the properties panel");
            ui.add_space(8.0);
            ui.label(RichText::new("TOUCHPAD AND MOUSE").small().strong().weak());
            ui.checkbox(&mut self.scroll_zooms, "Scroll zooms (touchpad)").on_hover_text("Two-finger scrolling up and down zooms; Shift + scroll pans. Ctrl + scroll always zooms.");
            ui.add_space(8.0);
            if ui.button("Reset to defaults").clicked() {
                self.set_prefs(Prefs::default());
            }
        });
        self.settings_open = open;
        let now = self.current_prefs();
        if now != self.prefs {
            if !cfg!(test) && self.screenshot_path.is_none() {
                save_prefs(&now);
            }
            self.prefs = now;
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
        if let Some(id) = self.diagram().map(|d| d.id) {
            self.views.insert(id, (pan, zoom.clamp(ZOOM_MIN, ZOOM_MAX)));
        }
    }
    /// Opens the first diagram whose name starts with `name` (for `--diagram`).
    /// Pick the first diagram whose whole name matches `pattern`, as the original's command line
    /// does: any case, `*` for any run of characters, `?` for one (see MECHANICS.md).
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
            model::snap(v, GRID)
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
                p.diagrams.push(Diagram::new(id, "Class Diagram 1".into(), "Class Diagram".into()));
                self.replace_project(p, None);
                self.status = "New project".into();
            }
            Pending::Open(None) => {
                self.ask_file(Picked::Open, || {
                    let mut dialog = rfd::FileDialog::new().add_filter("Diagrams", &interop::Format::all_open_extensions());
                    for f in [interop::Format::VisualCraft, interop::Format::Vpp, interop::Format::Mermaid, interop::Format::PlantUml, interop::Format::DrawIo, interop::Format::Xmi, interop::Format::Dot] {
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
                    rfd::FileDialog::new().add_filter("VisualCraft project", &[FILE_EXTENSION]).add_filter("Visual Paradigm project", &["vpp"]).set_file_name(name).save_file()
                });
            }
        }
    }

    /// Save to `path`: a .vpp is written as a Visual Paradigm project, anything else as ours.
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
        };
        if spec.shape() == Shape::Classifier {
            // The original starts small and fits the shape to its text; do the same.
            let longest = node.body.lines().chain(std::iter::once(node.name.as_str())).map(|l| l.chars().count()).max().unwrap_or(0);
            let up = |v: f32| (v / GRID).ceil() * GRID;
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
        self.status = "Deleted (Ctrl+Z brings it back)".into();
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
        // The original shifts the n-th paste since a copy by 10 x n (v.did.ama constructor, v.cfm.f.f counter).
        let offset = PASTE_STEP;
        if self.clipboard.0.is_empty() || self.diagram().is_none() {
            return;
        }
        self.checkpoint();
        let (nodes, edges) = self.clipboard.clone();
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
        self.paste();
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
        let placed = layout::layered(d, &self.cat, &movable, origin, GRID, false);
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

    /// Fit the diagram in the window as the original does (v.boo.p.d / a(Rectangle2D)):
    /// pad the area by 1/20 of its size on each side, scale so it fits, centre it.
    fn fit_view(&mut self) {
        let Some(b) = self.diagram().and_then(|d| d.bounds()) else {
            self.set_view_state(vec2(40.0, 40.0), 1.0);
            return;
        };
        let b = b.expand2(b.size() / 20.0);
        let avail = self.canvas_rect.size();
        if avail.x <= 0.0 || avail.y <= 0.0 || b.width() <= 0.0 || b.height() <= 0.0 {
            return;
        }
        let zoom = (avail.x / b.width()).min(avail.y / b.height()).clamp(ZOOM_MIN, ZOOM_MAX);
        let pan = avail / 2.0 - b.center().to_vec2() * zoom;
        self.set_view_state(pan, zoom);
    }

    fn zoom_by(&mut self, factor: f32, around: Option<Pos2>) {
        let (_, zoom) = self.view_state();
        self.zoom_to(zoom * factor, around);
    }

    /// Zoom In / Zoom Out as in the original: a fixed step of 0.1, within the zoom limits.
    fn zoom_step(&mut self, up: bool) {
        let (_, zoom) = self.view_state();
        self.zoom_to(if up { zoom + ZOOM_STEP } else { zoom - ZOOM_STEP }, None);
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
            if let Some(path) = d.edges.iter().find(|e| e.id == self.sel[0]).and_then(|e| render::edge_path(d, e, &self.cat)) {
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
        let Some(e) = d.edges.iter().find(|e| e.id == id) else { return };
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
}

impl App {
    /// One frame of the whole window.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.style_applied != Some(self.dark) {
            apply_style(&ctx, self.dark);
            self.style_applied = Some(self.dark);
        }
        self.frames += 1;
        self.handle_close(&ctx);
        self.handle_shortcuts(&ctx);
        self.handle_capture(&ctx);
        self.poll_file_window(&ctx);
        if std::mem::take(&mut self.close_now) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let title = format!("{}{} — VisualCraft", if self.dirty() { "● " } else { "" }, self.project.name);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        let wide = ctx.content_rect().width() >= 1100.0;
        // Floating white cards on a soft grey backdrop: the sidebar and properties run full
        // height, the toolbar card sits over the canvas between them.
        let dark = self.dark;
        let around = |l: i8, r: i8, t: i8, b: i8| egui::Frame::new().fill(backdrop(dark)).inner_margin(egui::Margin { left: l, right: r, top: t, bottom: b });
        let fill = |ui: &mut egui::Ui| ui.set_min_size(ui.available_size());
        egui::Panel::left("left").show_separator_line(false).frame(around(12, 6, 12, 12)).default_size(if wide { 270.0 } else { 220.0 }).min_size(190.0).show(ui, |ui| {
            card(dark).show(ui, |ui| {
                fill(ui);
                self.left_panel(ui)
            });
        });
        // On narrow screens the properties panel only opens for a selection, leaving room to draw.
        if wide || self.show_props || !self.sel.is_empty() {
            egui::Panel::right("right").show_separator_line(false).frame(around(6, 12, 12, 12)).default_size(if wide { 290.0 } else { 250.0 }).min_size(220.0).show(ui, |ui| {
                card(dark).show(ui, |ui| {
                    fill(ui);
                    self.right_panel(ui)
                });
            });
        }
        egui::Panel::top("menu").show_separator_line(false).frame(around(6, 6, 12, 6)).show(ui, |ui| {
            card(dark).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.top_bar(ui)
            });
        });
        egui::Panel::bottom("status").show_separator_line(false).frame(around(10, 10, 0, 4)).exact_size(26.0).show(ui, |ui| self.status_bar(ui));
        let bg = if dark { Color32::from_rgb(15, 19, 28) } else { Color32::from_rgb(247, 248, 250) };
        egui::CentralPanel::default().frame(around(6, 6, 6, 6)).show(ui, |ui| {
            egui::Frame::new().fill(bg).stroke(Stroke::new(1.0, card_line(dark))).corner_radius(16).show(ui, |ui| {
                fill(ui);
                self.canvas(ui)
            });
        });

        self.new_diagram_window(&ctx);
        self.settings_window(&ctx);
        self.rename_window(&ctx);
        self.confirm_window(&ctx);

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
        let typing = ctx.egui_wants_keyboard_input();
        let cmd = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        let cmd_shift = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, k));
        if cmd_shift(Key::S) {
            self.save(true, Pending::None);
        }
        if cmd(Key::S) {
            self.save(false, Pending::None);
        }
        if cmd(Key::O) {
            self.request(Pending::Open(None));
        }
        if cmd(Key::N) {
            self.open_new_diagram();
        }
        if typing || self.editing.is_some() {
            return;
        }
        if cmd_shift(Key::Z) || cmd(Key::Y) {
            self.do_redo();
        }
        if cmd(Key::Z) {
            self.do_undo();
        }
        if cmd(Key::C) {
            self.copy_selection();
        }
        if cmd(Key::X) {
            self.copy_selection();
            self.delete_selection();
        }
        if cmd(Key::V) {
            self.paste();
        }
        if cmd(Key::D) {
            self.duplicate();
        }
        if cmd(Key::A) {
            self.select_all();
        }
        if cmd(Key::Num0) {
            let (pan, _) = self.view_state();
            self.set_view_state(pan, 1.0);
        }
        if cmd(Key::Num1) {
            self.fit_view();
        }
        if cmd(Key::Equals) || cmd(Key::Plus) {
            self.zoom_step(true);
        }
        if cmd(Key::Minus) {
            self.zoom_step(false);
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
        let step = if self.snap { GRID } else { 1.0 };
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
        let text = d.node(id).map(|n| n.name.clone()).or_else(|| d.edges.iter().find(|e| e.id == id).map(|e| e.name.clone()));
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
        ui.horizontal_wrapped(|ui| {
            // Where you are: project / diagram, like a breadcrumb.
            // It takes only the room the buttons leave, and is cut short (or left out) to fit.
            let here = self.diagram().map(|d| d.name.clone()).unwrap_or_default();
            let room = (ui.available_width() - 620.0).min(380.0);
            if room > 80.0 {
                let strong = ui.visuals().strong_text_color();
                let project = self.project.name.clone();
                ui.allocate_ui_with_layout(vec2(room, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(RichText::new(format!("{project} /")).weak().size(14.0)).truncate());
                    ui.add(egui::Label::new(RichText::new(here).strong().size(14.0).color(strong)).truncate());
                });
                ui.add_space(6.0);
            }
            ui.menu_button("File", |ui| self.file_menu(ui));
            ui.menu_button("Edit", |ui| self.edit_menu(ui));
            ui.menu_button("View", |ui| {
                if ui.add(egui::Button::new("Zoom in").shortcut_text("Ctrl +")).clicked() {
                    self.zoom_step(true);
                }
                if ui.add(egui::Button::new("Zoom out").shortcut_text("Ctrl -")).clicked() {
                    self.zoom_step(false);
                }
                if ui.add(egui::Button::new("Actual size").shortcut_text("Ctrl 0")).clicked() {
                    let (p, _) = self.view_state();
                    self.set_view_state(p, 1.0);
                }
                if ui.add(egui::Button::new("Fit diagram").shortcut_text("Ctrl 1")).clicked() {
                    self.fit_view();
                }
                ui.separator();
                ui.checkbox(&mut self.show_grid, "Show grid");
                ui.checkbox(&mut self.snap, "Snap to grid");
                ui.checkbox(&mut self.show_props, "Always show properties");
                ui.checkbox(&mut self.scroll_zooms, "Scroll zooms (touchpad)").on_hover_text("Two-finger scrolling up and down zooms; Shift + scroll pans. Ctrl + scroll always zooms.");
                ui.checkbox(&mut self.dark, "Dark mode");
                ui.separator();
                if ui.button("Settings…").clicked() {
                    self.settings_open = true;
                }
            });
            ui.menu_button("Arrange", |ui| self.arrange_menu(ui));
            ui.separator();
            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                self.do_undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Ctrl+Y").clicked() {
                self.do_redo();
            }
            // The right-hand group only gets its own corner when there is room for it.
            // (A wrapping row reports its full width as available, so measure from the cursor.)
            if ui.max_rect().right() - ui.cursor().left() > 300.0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.save_group(ui, true));
            } else {
                ui.separator();
                self.save_group(ui, false);
            }
        });
    }

    /// Save, Export and the theme toggle. `reversed` for a right-to-left layout.
    fn save_group(&mut self, ui: &mut egui::Ui, reversed: bool) {
        let mut order = [0, 1, 2];
        if reversed {
            order.reverse();
        }
        for i in order {
            match i {
                0 => {
                    if ui.add(egui::Button::new(RichText::new("Save").color(Color32::WHITE)).fill(ACCENT)).on_hover_text("Ctrl+S").clicked() {
                        self.save(false, Pending::None);
                    }
                }
                1 => {
                    ui.menu_button("Export", |ui| self.export_menu(ui));
                }
                _ => {
                    if ui.button("Settings").on_hover_text("Theme (light or dark), grid, touchpad").clicked() {
                        self.settings_open = !self.settings_open;
                    }
                }
            }
        }
    }

    /// Every way out of VisualCraft in one place: pictures and other diagram formats.
    fn export_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Picture (PNG)…").clicked() {
            self.export_png();
            ui.close();
        }
        if ui.button("Drawing (SVG)…").clicked() {
            self.export_svg();
            ui.close();
        }
        ui.separator();
        if ui.button("Visual Paradigm project (.vpp, all diagrams)…").clicked() {
            let name = format!("{}.vpp", sanitize(&self.project.name));
            self.ask_file(Picked::Vpp, move || rfd::FileDialog::new().add_filter("Visual Paradigm project", &["vpp"]).set_file_name(name).save_file());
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
        if ui.add(egui::Button::new("Open… (also .vpp, Mermaid, PlantUML, draw.io, XMI, DOT)").shortcut_text("Ctrl+O")).clicked() {
            self.request(Pending::Open(None));
            ui.close();
        }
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
        if ui.add(egui::Button::new("Save").shortcut_text("Ctrl+S")).clicked() {
            self.save(false, Pending::None);
            ui.close();
        }
        if ui.add(egui::Button::new("Save as…").shortcut_text("Ctrl+Shift+S")).clicked() {
            self.save(true, Pending::None);
            ui.close();
        }
        ui.separator();
        ui.menu_button("Export", |ui| self.export_menu(ui));
        ui.separator();
        if ui.button("Quit").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    }

    fn edit_menu(&mut self, ui: &mut egui::Ui) {
        let has_sel = !self.sel.is_empty();
        if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
            self.do_undo();
        }
        if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
            self.do_redo();
        }
        ui.separator();
        if ui.add_enabled(has_sel, egui::Button::new("Cut").shortcut_text("Ctrl+X")).clicked() {
            self.copy_selection();
            self.delete_selection();
            ui.close();
        }
        if ui.add_enabled(has_sel, egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
            self.copy_selection();
            ui.close();
        }
        if ui.add_enabled(!self.clipboard.0.is_empty(), egui::Button::new("Paste").shortcut_text("Ctrl+V")).clicked() {
            self.paste();
            ui.close();
        }
        if ui.add_enabled(has_sel, egui::Button::new("Duplicate").shortcut_text("Ctrl+D")).clicked() {
            self.duplicate();
            ui.close();
        }
        if ui.add_enabled(has_sel, egui::Button::new("Delete").shortcut_text("Del")).clicked() {
            self.delete_selection();
            ui.close();
        }
        ui.separator();
        if ui.add(egui::Button::new("Select all").shortcut_text("Ctrl+A")).clicked() {
            self.select_all();
            ui.close();
        }
        if ui.add_enabled(self.sel.len() == 1, egui::Button::new("Rename").shortcut_text("F2")).clicked() {
            self.start_editing_selected();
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

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            let hint = match &self.tool {
                Tool::Select => "Click to select · drag to move · drag the blue dot to connect · double-click to rename".to_string(),
                Tool::Place(e) => format!("Click the canvas to place a {} · Shift keeps the tool · Esc cancels", self.cat.spec(e).label),
                Tool::Connect(e) => format!("Drag from one shape to another to draw a {} · Esc cancels", self.cat.spec(e).label),
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(d) = self.diagram() {
                    ui.label(RichText::new(format!("{} shapes · {} connectors", d.nodes.len(), d.edges.len())).small().weak());
                    ui.separator();
                }
                ui.add(egui::Label::new(RichText::new(&self.status).small()).truncate());
                ui.separator();
                // Whatever room is left goes to the hint, cut short on small windows.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(hint).small().weak()).truncate());
                });
            });
        });
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        // The brand heads the sidebar, as in the cards design.
        ui.horizontal(|ui| {
            let (logo, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            paint_logo(ui.painter(), logo);
            ui.label(RichText::new("VisualCraft").strong().size(17.0).color(ACCENT));
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            section(ui, "Diagrams");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("+ New").on_hover_text("Ctrl+N").clicked() {
                    self.open_new_diagram();
                }
            });
        });
        ui.add_space(2.0);
        let mut select = None;
        let mut action: Option<(&str, usize)> = None;
        egui::ScrollArea::vertical().id_salt("diagrams").max_height(ui.available_height() * 0.3).show(ui, |ui| {
            for (i, d) in self.project.diagrams.iter().enumerate() {
                let fam = self.cat.diagram(&d.kind).map(|t| t.family.as_str()).unwrap_or("");
                let r = list_row(ui, i == self.current, fam, &d.kind, &d.name).on_hover_text(&d.kind);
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
                ui.label(RichText::new("No diagrams yet").weak());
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
                self.project.diagrams.remove(i);
                self.after_history();
                self.status = "Diagram deleted (Ctrl+Z brings it back)".into();
            }
            _ => {}
        }

        ui.separator();
        section(ui, "Shapes");
        ui.add(egui::TextEdit::singleline(&mut self.palette_query).hint_text("Search shapes").desired_width(f32::INFINITY));
        ui.add_space(4.0);
        let Some(kind) = self.diagram().map(|d| d.kind.clone()) else {
            ui.label(RichText::new("Create a diagram to start drawing").weak());
            return;
        };
        let q = self.palette_query.to_lowercase();
        let matches = |cat: &Catalog, e: &String| q.is_empty() || cat.spec(e).label.to_lowercase().contains(&q) || e.to_lowercase().contains(&q);
        let own: Vec<String> = self.cat.diagram(&kind).map(|d| d.elements.clone()).unwrap_or_default();
        let mine: Vec<String> = own.iter().filter(|e| matches(&self.cat, e)).cloned().collect();
        // A search also finds shapes from every other diagram type, listed after this one's.
        let mut others: Vec<String> = vec![];
        if !q.is_empty() {
            others = self.cat.diagrams.iter().flat_map(|d| d.elements.iter()).filter(|e| !own.contains(e) && matches(&self.cat, e)).cloned().collect();
            others.sort();
            others.dedup();
        }
        let pal = self.palette();
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("palette").show(ui, |ui| {
            let (nodes, edges): (Vec<String>, Vec<String>) = mine.iter().cloned().partition(|e| !self.cat.spec(e).is_edge());
            for (title, group) in [("Shapes", nodes), ("Connectors", edges), ("Other diagram types", others.clone())] {
                if group.is_empty() {
                    continue;
                }
                ui.label(RichText::new(title).small().weak());
                ui.add_space(2.0);
                if let Some(e) = self.palette_tiles(ui, &group, &pal) {
                    pick = Some(e);
                }
                ui.add_space(8.0);
            }
            if mine.is_empty() && others.is_empty() {
                ui.label(RichText::new("No shapes match").weak());
            }
        });
        if let Some(e) = pick {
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

    /// Shapes as a grid of small tiles: a preview with its name underneath. Returns a click.
    fn palette_tiles(&self, ui: &mut egui::Ui, elems: &[String], pal: &Palette) -> Option<String> {
        const TILE: Vec2 = vec2(68.0, 60.0);
        let per_row = ((ui.available_width() + 4.0) / (TILE.x + 4.0)).floor().max(1.0) as usize;
        let tile_w = (ui.available_width() - 4.0 * (per_row as f32 - 1.0)) / per_row as f32;
        let mut pick = None;
        for row in elems.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for e in row {
                    let spec = self.cat.spec(e);
                    let active = matches!(&self.tool, Tool::Place(x) | Tool::Connect(x) if x == e);
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, TILE.y), Sense::click());
                    let v = ui.visuals();
                    let (bg, border) = if active {
                        (ACCENT.gamma_multiply(0.16), ACCENT)
                    } else if resp.hovered() {
                        (v.widgets.hovered.weak_bg_fill, v.widgets.hovered.bg_stroke.color)
                    } else {
                        (Color32::TRANSPARENT, Color32::TRANSPARENT)
                    };
                    ui.painter().rect(rect, CornerRadius::same(8), bg, Stroke::new(1.0, border), egui::StrokeKind::Inside);
                    let icon = Rect::from_center_size(pos2(rect.center().x, rect.top() + 21.0), vec2((tile_w - 20.0).min(40.0), 24.0));
                    paint_icon(ui.painter(), &spec, icon, pal);
                    let label = ui.painter().layout(spec.label.clone(), FontId::proportional(10.5), v.text_color(), rect.width() - 6.0);
                    let first = label.rows.first().map(|r| r.text()).unwrap_or_default();
                    let shown = if label.rows.len() > 1 { format!("{}…", first.trim_end()) } else { spec.label.clone() };
                    ui.painter().text(pos2(rect.center().x, rect.bottom() - 11.0), Align2::CENTER_CENTER, shown, FontId::proportional(10.5), v.text_color());
                    if resp.on_hover_text(&spec.label).clicked() {
                        pick = Some(e.clone());
                    }
                }
            });
            ui.add_space(4.0);
        }
        pick
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        section(ui, "Properties");
        ui.add_space(4.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            let Some(d) = self.diagram() else {
                ui.label(RichText::new("No diagram open").weak());
                return;
            };
            let sel = self.sel.clone();
            let node_sel: Vec<u64> = sel.iter().copied().filter(|id| d.node(*id).is_some()).collect();
            let edge_sel: Vec<u64> = sel.iter().copied().filter(|id| d.edges.iter().any(|e| e.id == *id)).collect();
            if sel.len() == 1 && node_sel.len() == 1 {
                self.node_properties(ui, node_sel[0]);
            } else if sel.len() == 1 && edge_sel.len() == 1 {
                self.edge_properties(ui, edge_sel[0]);
            } else if sel.len() > 1 {
                self.multi_properties(ui, sel.len());
            } else {
                self.diagram_properties(ui);
            }
        });
    }

    fn multi_properties(&mut self, ui: &mut egui::Ui, count: usize) {
        ui.label(format!("{count} items selected"));
        ui.add_space(8.0);
        ui.label(RichText::new("Align").small().weak());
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
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Same width").clicked() {
                self.align("width");
            }
            if ui.button("Same height").clicked() {
                self.align("height");
            }
        });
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

    fn diagram_properties(&mut self, ui: &mut egui::Ui) {
        let idx = self.current;
        let kind = self.project.diagrams[idx].kind.clone();
        let fam = self.cat.diagram(&kind).map(|t| t.family.clone()).unwrap_or_default();
        ui.label(RichText::new(&kind).strong());
        ui.label(RichText::new(fam).small().weak());
        ui.add_space(8.0);
        ui.label("Diagram name");
        let mut name = self.project.diagrams[idx].name.clone();
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.project.diagrams[idx].name = name);
        ui.add_space(6.0);
        ui.label("Project name");
        let mut pname = self.project.name.clone();
        let r = ui.add(egui::TextEdit::singleline(&mut pname).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.project.name = pname);
        ui.add_space(6.0);
        ui.label("Connectors");
        let mut style = self.project.diagrams[idx].connectors;
        egui::ComboBox::from_id_salt(("connectors", idx)).selected_text(style.label()).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
            for s in model::ConnectorStyle::ALL {
                ui.selectable_value(&mut style, s, s.label());
            }
        });
        if style != self.project.diagrams[idx].connectors {
            self.checkpoint();
            self.project.diagrams[idx].connectors = style;
        }
        ui.add_space(12.0);
        let d = &self.project.diagrams[idx];
        ui.label(RichText::new(format!("{} shapes, {} connectors", d.nodes.len(), d.edges.len())).weak());
        ui.add_space(12.0);
        ui.label(RichText::new("Tips").small().strong().weak());
        for tip in [
            "Pick a shape on the left, then click the canvas.",
            "Select a shape and drag its blue dot onto another shape to connect them.",
            "Double-click a shape to rename it.",
            "Scroll to pan; pinch or Ctrl+scroll to zoom.",
            "Arrange > Tidy up layout sorts shapes into layers.",
        ] {
            ui.label(RichText::new(format!("• {tip}")).small());
        }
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

    /// Named details: a use case always offers the original's set (ID, level, status,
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
        egui::CollapsingHeader::new(RichText::new("Details").strong()).id_salt(("details", id)).default_open(true).show(ui, |ui| {
            for key in &keys {
                ui.label(RichText::new(key).small().weak());
                let current = node.prop(key).to_string();
                let kind = template.iter().find(|(k, _)| k == key).map(|(_, kind)| kind);
                let k = key.clone();
                if let Some(DetailKind::Choice(options)) = kind {
                    let mut chosen = current.clone();
                    egui::ComboBox::from_id_salt(("detail", id, key.as_str())).selected_text(if chosen.is_empty() { "—" } else { chosen.as_str() }).width(ui.available_width()).show_ui(ui, |ui| {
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
                let r = ui.add(edit.desired_width(f32::INFINITY).id_salt(("detail", id, key.as_str())));
                self.text_changed(r, |app| app.update_node(id, |n| n.set_prop(&k, v)));
            }
            // Button first, right to left, so the box only takes the room left over (a fixed guess
            // made the row overflow, and the panel grew by a little every frame).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let key = self.new_detail.trim().to_string();
                let add = ui.add_enabled(!key.is_empty(), egui::Button::new("Add")).clicked();
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_detail).hint_text("New detail name").desired_width(ui.available_width()));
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
        let pal = self.palette();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(40.0, 28.0), Sense::hover());
            paint_icon(ui.painter(), &spec, rect, &pal);
            ui.vertical(|ui| {
                ui.label(RichText::new(&spec.label).strong());
                ui.label(RichText::new(&spec.id).small().weak());
            });
        });
        ui.add_space(8.0);
        ui.label("Name");
        let mut name = node.name.clone();
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.update_node(id, |n| n.name = name));
        ui.add_space(4.0);
        ui.label("Stereotype");
        let mut st = node.stereotype.clone();
        let hint = spec.keyword.clone().unwrap_or_else(|| "e.g. entity".into());
        let r = ui.add(egui::TextEdit::singleline(&mut st).hint_text(hint).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.update_node(id, |n| n.stereotype = st));
        ui.add_space(4.0);
        let classifier = spec.shape() == Shape::Classifier;
        ui.label(if classifier { "Compartments (a line with -- starts the next one)" } else { "Text" });
        let mut body = node.body.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut body).code_editor().desired_rows(if classifier { 6 } else { 3 }).desired_width(f32::INFINITY));
        let body_spec = spec.clone();
        self.text_changed(r, |app| {
            app.update_node(id, |n| {
                n.body = body;
                let min = render::min_height(n, &body_spec);
                if n.rect[3] < min {
                    n.rect[3] = model::snap(min + 5.0, GRID).max(min);
                }
            })
        });
        ui.add_space(4.0);
        ui.label("Description");
        let mut doc = node.doc.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut doc).desired_rows(3).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.update_node(id, |n| n.doc = doc));
        ui.add_space(8.0);
        self.node_details(ui, &node);
        ui.horizontal(|ui| {
            ui.label("Fill");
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
        ui.add_space(6.0);
        let mut r = node.rect;
        let mut changed = false;
        let mut started = false;
        egui::Grid::new("geom").num_columns(4).show(ui, |ui| {
            for (i, label) in ["X", "Y", "W", "H"].iter().enumerate() {
                ui.label(*label);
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
        let Some(edge) = self.diagram().and_then(|d| d.edges.iter().find(|e| e.id == id)).cloned() else { return };
        let spec = self.cat.spec(&edge.elem);
        ui.label(RichText::new(&spec.label).strong());
        ui.label(RichText::new("Connector").small().weak());
        ui.add_space(8.0);
        let kind = self.diagram().map(|d| d.kind.clone()).unwrap_or_default();
        let mut choices: Vec<String> = self.cat.diagram(&kind).map(|d| d.elements.iter().filter(|e| self.cat.spec(e).is_edge()).cloned().collect()).unwrap_or_default();
        if !choices.contains(&edge.elem) {
            choices.insert(0, edge.elem.clone());
        }
        let mut chosen = edge.elem.clone();
        egui::ComboBox::from_label("Type").selected_text(&spec.label).show_ui(ui, |ui| {
            for c in &choices {
                ui.selectable_value(&mut chosen, c.clone(), self.cat.spec(c).label);
            }
        });
        if chosen != edge.elem {
            self.checkpoint();
            self.update_edge(id, |e| e.elem = chosen);
        }
        ui.add_space(4.0);
        for (label, field) in [("Name", 0), ("Source end (role / multiplicity)", 1), ("Target end (role / multiplicity)", 2)] {
            ui.label(label);
            let mut v = match field {
                0 => edge.name.clone(),
                1 => edge.from_label.clone(),
                _ => edge.to_label.clone(),
            };
            let r = ui.add(egui::TextEdit::singleline(&mut v).desired_width(f32::INFINITY));
            self.text_changed(r, |app| {
                app.update_edge(id, |e| match field {
                    0 => e.name = v,
                    1 => e.from_label = v,
                    _ => e.to_label = v,
                })
            });
            ui.add_space(4.0);
        }
        ui.label("Description");
        let mut doc = edge.doc.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut doc).desired_rows(3).desired_width(f32::INFINITY));
        self.text_changed(r, |app| app.update_edge(id, |e| e.doc = doc));
        ui.add_space(6.0);
        // Like the original's per-connector menu: "Follow Diagram" first, then the five styles.
        ui.label("Style");
        let current = self.diagram().and_then(|d| d.edges.iter().find(|e| e.id == id)).and_then(|e| e.style);
        let mut style = current;
        let name = |s: Option<model::ConnectorStyle>| s.map_or("Follow Diagram", |s| s.label());
        egui::ComboBox::from_id_salt(("edge-style", id)).selected_text(name(style)).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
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

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        self.canvas_rect = resp.rect;
        let rect = resp.rect;
        let Some(id) = self.diagram().map(|d| d.id) else {
            painter.text(rect.center(), Align2::CENTER_CENTER, "Create a diagram with + New", FontId::proportional(18.0), Color32::GRAY);
            return;
        };
        let resized = matches!(self.auto_fit, Some((d, size)) if d == id && size != rect.size());
        if !self.views.contains_key(&id) || resized {
            self.fit_view();
            self.auto_fit = Some((id, rect.size()));
        }

        // Zoom and pan with the wheel or trackpad.
        let pinched = self.pinch.as_ref().map_or(1.0, |p| p.take());
        if resp.hovered() {
            // Pinch and Ctrl + scroll arrive as zoom; on Linux Wayland pinches come from our own
            // listener (see pinch.rs). "Scroll zooms" turns two-finger up/down scrolling into zoom
            // for touchpads that can't pinch.
            let (scroll, zoom_delta, hover, shift) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos(), i.modifiers.shift));
            // A mouse wheel's Ctrl + notch zooms by the original's flat step around the pointer
            // (v.ceq.lv.a(MouseWheelEvent,..): one a(Point)/b(Point) = zoom ± 0.1 per notch).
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

        let painter = painter.with_clip_rect(rect);
        let pal = self.palette();
        self.paint_grid(&painter, rect);
        let items = render::diagram_items(self.diagram().unwrap(), &self.cat, &pal);
        render::paint(&painter, &items, &self.view());

        self.canvas_input(ui, &resp);
        if !self.hide_selection {
            self.paint_overlay(ui, &painter, &resp);
        }
        self.inline_editor(ui);
        self.details_tooltip(&resp);
        resp.context_menu(|ui| self.context_menu(ui));
        if !self.hide_selection {
            self.zoom_controls(ui, rect);
        }
    }

    /// A small floating zoom bar in the canvas corner.
    fn zoom_controls(&mut self, ui: &mut egui::Ui, canvas: Rect) {
        let size = vec2(150.0, 34.0);
        egui::Area::new(egui::Id::unique("zoom-bar"))
            .fixed_pos(canvas.right_bottom() - size - vec2(12.0, 12.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).inner_margin(4).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button(" - ").on_hover_text("Zoom out (Ctrl -)").clicked() {
                            self.zoom_step(false);
                        }
                        let (_, zoom) = self.view_state();
                        if ui.small_button(format!("{}%", (zoom * 100.0) as i32)).on_hover_text("Fit diagram (Ctrl 1)").clicked() {
                            self.fit_view();
                        }
                        if ui.small_button(" + ").on_hover_text("Zoom in (Ctrl +)").clicked() {
                            self.zoom_step(true);
                        }
                    });
                });
            });
    }

    fn paint_grid(&self, painter: &egui::Painter, rect: Rect) {
        if !self.show_grid || self.hide_selection {
            return;
        }
        let view = self.view();
        let mut step = GRID * view.zoom;
        while step < 12.0 {
            step *= 2.0;
        }
        let col = if self.dark { Color32::from_rgb(40, 52, 72) } else { Color32::from_rgb(214, 222, 233) };
        let o = view.origin + view.pan;
        let x0 = rect.left() + (o.x - rect.left()).rem_euclid(step);
        let y0 = rect.top() + (o.y - rect.top()).rem_euclid(step);
        let mut x = x0;
        while x < rect.right() {
            let mut y = y0;
            while y < rect.bottom() {
                painter.circle_filled(pos2(x, y), 1.0, col);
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
                        let orig = self.diagram().and_then(|d| d.edges.iter().find(|e| e.id == edge)).map(|e| e.label_offsets[slot]).unwrap_or_default();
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
                        if self.snap {
                            if let Some((_, r)) = orig.first() {
                                off.x = model::snap(r[0] + off.x, GRID) - r[0];
                                off.y = model::snap(r[1] + off.y, GRID) - r[1];
                            }
                        }
                        let orig = orig.clone();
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
                        let p = if self.snap { model::snap_pos(p, GRID) } else { p };
                        let mut r = orig;
                        if [0, 3, 5].contains(&handle) {
                            r.min.x = p.x.min(r.max.x - 6.0);
                        }
                        if [2, 4, 7].contains(&handle) {
                            r.max.x = p.x.max(r.min.x + 6.0);
                        }
                        if [0, 1, 2].contains(&handle) {
                            r.min.y = p.y.min(r.max.y - 6.0);
                        }
                        if [5, 6, 7].contains(&handle) {
                            r.max.y = p.y.max(r.min.y + 6.0);
                        }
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
                    let unchanged = self.diagram().and_then(|d| d.edges.iter().find(|e| e.id == edge)).is_none_or(|e| e.label_offsets[slot] == orig);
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
        let sel_stroke = Stroke::new(1.6, ACCENT);
        for id in &self.sel {
            if let Some(n) = d.node(*id) {
                let r = view.rect_to_screen(n.rect()).expand(3.0);
                painter.rect_stroke(r, CornerRadius::same(4), sel_stroke, StrokeKind::Outside);
                if self.sel.len() == 1 {
                    for h in handles(n.rect()) {
                        let hr = Rect::from_center_size(view.to_screen(h), vec2(8.0, 8.0));
                        painter.rect_filled(hr, CornerRadius::same(2), Color32::WHITE);
                        painter.rect_stroke(hr, CornerRadius::same(2), sel_stroke, StrokeKind::Middle);
                    }
                    let c = view.to_screen(connector_handle(n.rect()));
                    painter.circle_filled(c, 6.0, ACCENT);
                    painter.circle_stroke(c, 6.0, Stroke::new(2.0, Color32::WHITE));
                }
            } else if let Some(e) = d.edges.iter().find(|e| e.id == *id) {
                if let Some(path) = render::edge_path(d, e, &self.cat) {
                    let pts: Vec<Pos2> = path.iter().map(|p| view.to_screen(*p)).collect();
                    painter.add(egui::Shape::line(pts.clone(), Stroke::new(6.0, ACCENT.gamma_multiply(0.3))));
                    for p in [pts[0], pts[pts.len() - 1]] {
                        painter.circle_filled(p, 4.0, ACCENT);
                    }
                }
                // Moved texts show which connector they still belong to.
                for l in render::edge_labels(d, e, &self.cat) {
                    let r = view.rect_to_screen(l.rect());
                    painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, ACCENT.gamma_multiply(0.6)), StrokeKind::Outside);
                    if e.label_offsets[l.slot] != [0.0, 0.0] {
                        let home = view.to_screen(l.home);
                        let to = r.expand(2.0).clamp(home);
                        painter.extend(egui::Shape::dashed_line(&[home, to], Stroke::new(1.2, ACCENT), 5.0, 3.0));
                        painter.circle_filled(home, 3.0, ACCENT);
                    }
                }
            }
        }
        let pointer = ui.input(|i| i.pointer.hover_pos());
        match &self.drag {
            Drag::Marquee { start } => {
                if let Some(p) = pointer {
                    let r = Rect::from_two_pos(view.to_screen(*start), p);
                    painter.rect_filled(r, CornerRadius::ZERO, ACCENT.gamma_multiply(0.1));
                    painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, ACCENT), StrokeKind::Middle);
                }
            }
            Drag::End { edge, end } => {
                let fixed = d.edges.iter().find(|e| e.id == *edge).and_then(|e| render::edge_path(d, e, &self.cat)).map(|p| if *end == 0 { p[p.len() - 1] } else { p[0] });
                if let (Some(p), Some(a)) = (pointer, fixed) {
                    painter.extend(egui::Shape::dashed_line(&[view.to_screen(a), p], Stroke::new(2.0, ACCENT), 6.0, 4.0));
                    painter.circle_filled(p, 5.0, ACCENT);
                    if let Some(tn) = self.drop_target(view.to_diagram(p)).and_then(|t| d.node(t)) {
                        painter.rect_stroke(view.rect_to_screen(tn.rect()).expand(4.0), CornerRadius::same(4), Stroke::new(2.0, ACCENT), StrokeKind::Outside);
                    }
                }
            }
            Drag::Connect { from, .. } => {
                if let (Some(p), Some(n)) = (pointer, d.node(*from)) {
                    let a = view.to_screen(n.rect().center());
                    painter.extend(egui::Shape::dashed_line(&[a, p], Stroke::new(2.0, ACCENT), 6.0, 4.0));
                    if let Some(tn) = self.drop_target(view.to_diagram(p)).and_then(|t| d.node(t)) {
                        painter.rect_stroke(view.rect_to_screen(tn.rect()).expand(4.0), CornerRadius::same(4), Stroke::new(2.0, ACCENT), StrokeKind::Outside);
                    }
                }
            }
            _ => {}
        }
        if let (Tool::Place(elem), Some(p), true) = (&self.tool, pointer, resp.hovered()) {
            let spec = self.cat.spec(elem);
            let r = Rect::from_center_size(p, spec.size * view.zoom);
            painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.5, ACCENT.gamma_multiply(0.7)), StrokeKind::Middle);
            painter.text(r.center(), Align2::CENTER_CENTER, &spec.label, FontId::proportional(12.0), ACCENT);
        }
    }

    fn inline_editor(&mut self, ui: &mut egui::Ui) {
        let Some((id, mut text)) = self.editing.clone() else { return };
        let view = self.view();
        let Some(d) = self.diagram() else { return };
        let anchor = if let Some(n) = d.node(id) {
            view.rect_to_screen(n.rect())
        } else if let Some(path) = d.edges.iter().find(|e| e.id == id).and_then(|e| render::edge_path(d, e, &self.cat)) {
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
            let old = self.diagram().and_then(|d| d.node(id).map(|n| n.name.clone()).or_else(|| d.edges.iter().find(|e| e.id == id).map(|e| e.name.clone())));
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
                    self.fit_view();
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
        egui::Window::new("New diagram")
            .open(&mut open)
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
                    // Typing starts a new pick, like the original's list.
                    nd.chosen = None;
                }
                ui.add_space(6.0);
                // Families as chips; a search looks through all of them.
                ui.horizontal_wrapped(|ui| {
                    for f in &self.cat.families {
                        let on = nd.query.is_empty() && &nd.family == f;
                        if ui.add(egui::Button::selectable(on, RichText::new(f).color(if on { Color32::WHITE } else { ui.visuals().text_color() })).corner_radius(CornerRadius::same(12))).clicked() {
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
                        let bg = if selected { ACCENT.gamma_multiply(0.14) } else if r.hovered() { v.widgets.hovered.weak_bg_fill } else { Color32::TRANSPARENT };
                        ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
                        // Preview: the diagram type's first shape, on a soft tile.
                        let tile = Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(48.0, 40.0));
                        ui.painter().rect_filled(tile, CornerRadius::same(8), family_colour(&d.family).gamma_multiply(0.15));
                        if let Some(first) = d.elements.iter().find(|e| !self.cat.spec(e).is_edge()) {
                            paint_icon(ui.painter(), &self.cat.spec(first), tile.shrink2(vec2(8.0, 9.0)), &pal);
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
                        let ok = ui.add_enabled(picked.is_some(), egui::Button::new(RichText::new("Create").color(Color32::WHITE)).fill(ACCENT));
                        if ok.clicked() {
                            create = picked.clone();
                        }
                    });
                });
            });
        if let Some(kind) = create {
            self.checkpoint();
            let id = self.project.new_id();
            let count = self.project.diagrams.iter().filter(|d| d.kind == kind).count() + 1;
            let name = if nd.name.trim().is_empty() { format!("{kind} {count}") } else { nd.name.trim().to_string() };
            self.project.diagrams.push(Diagram::new(id, name, kind.clone()));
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
        egui::Window::new("Rename diagram").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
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
        if keep {
            self.rename_diagram = Some((i, name));
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        if matches!(self.confirm, Pending::None) {
            return;
        }
        let mut choice = None;
        egui::Window::new("Unsaved changes").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.label(format!("“{}” has changes that aren't saved yet.", self.project.name));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Save").color(Color32::WHITE)).fill(ACCENT)).clicked() {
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
        let Some(c) = choice else { return };
        let action = std::mem::replace(&mut self.confirm, Pending::None);
        match c {
            0 => self.save(false, action),
            1 if matches!(action, Pending::Quit) => {
                self.saved = self.project.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            1 => self.run_pending(action),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

/// The soft grey the cards float on.
fn backdrop(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(9, 12, 18)
    } else {
        Color32::from_rgb(238, 239, 242)
    }
}

/// A card's fill: white (or slate in dark mode).
fn card_fill(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(21, 26, 36)
    } else {
        Color32::WHITE
    }
}

/// The hairline around cards, outlined buttons and the selected row.
fn card_line(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(44, 50, 64)
    } else {
        Color32::from_rgb(226, 228, 233)
    }
}

/// A floating card: rounded, a hairline border and a faint shadow.
fn card(dark: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(card_fill(dark))
        .stroke(Stroke::new(1.0, card_line(dark)))
        .corner_radius(16)
        .inner_margin(14)
        .shadow(egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(if dark { 70 } else { 10 }) })
}

/// A section heading: plain words in bold, as in the cards' design.
fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(15.0).color(ui.visuals().strong_text_color()));
}

fn apply_style(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.hyperlink_color = ACCENT;
    let r = CornerRadius::same(10);
    visuals.widgets.noninteractive.corner_radius = r;
    visuals.widgets.inactive.corner_radius = r;
    visuals.widgets.hovered.corner_radius = r;
    visuals.widgets.active.corner_radius = r;
    visuals.widgets.open.corner_radius = r;
    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.menu_corner_radius = CornerRadius::same(12);
    // Buttons are outlined cards: the card's fill with a hairline border, a light grey on hover.
    let (fill, hover, field) = if dark {
        (card_fill(true), Color32::from_rgb(32, 38, 52), Color32::from_rgb(14, 18, 26))
    } else {
        (Color32::WHITE, Color32::from_rgb(245, 246, 248), Color32::from_rgb(245, 246, 248))
    };
    visuals.panel_fill = card_fill(dark);
    visuals.window_fill = card_fill(dark);
    visuals.window_stroke = Stroke::new(1.0, card_line(dark));
    visuals.extreme_bg_color = field;
    visuals.faint_bg_color = hover;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, card_line(dark));
    visuals.widgets.inactive.weak_bg_fill = fill;
    visuals.widgets.inactive.bg_fill = fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, card_line(dark));
    visuals.widgets.hovered.weak_bg_fill = hover;
    visuals.widgets.hovered.bg_fill = hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, card_line(dark));
    visuals.widgets.open.weak_bg_fill = hover;
    visuals.widgets.active.weak_bg_fill = hover;
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
    });
}

fn family_colour(f: &str) -> Color32 {
    match f {
        "UML" => Color32::from_rgb(99, 102, 241),
        "SysML" => Color32::from_rgb(14, 165, 233),
        "Business" => Color32::from_rgb(16, 185, 129),
        "Data" => Color32::from_rgb(245, 158, 11),
        "Software Architecture" => Color32::from_rgb(236, 72, 153),
        "Enterprise Architecture" => Color32::from_rgb(139, 92, 246),
        "Wireframes & UI" => Color32::from_rgb(100, 116, 139),
        _ => Color32::from_rgb(239, 68, 68),
    }
}

/// A small white picture of a diagram type inside its badge: a class box for class diagrams,
/// lifelines for sequence diagrams, an oval for use cases and so on. Types without a picture of
/// their own show their first letter.
/// The app's mark, kept minimal: two dots joined by one line in the accent colour, a single
/// connector, which is what a diagram is made of.
fn paint_logo(p: &egui::Painter, r: Rect) {
    let a = r.left_bottom() + vec2(4.0, -5.0);
    let b = r.right_top() + vec2(-5.0, 5.0);
    p.line_segment([a, b], Stroke::new(2.0, ACCENT));
    p.circle_filled(a, 3.5, ACCENT);
    p.circle_filled(b, 3.5, ACCENT);
}

fn paint_kind_glyph(p: &egui::Painter, r: Rect, kind: &str) {
    let k = kind.to_lowercase();
    let w = Stroke::new(1.2, Color32::WHITE);
    let c = r.center();
    let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
    let line = |a: Pos2, b: Pos2| p.line_segment([a, b], w);
    let has = |words: &[&str]| words.iter().any(|x| k.contains(x));
    if has(&["sequence", "communication", "interaction overview", "timing"]) {
        // Two lifelines with a message between them.
        for x in [0.3, 0.7] {
            p.rect_filled(Rect::from_center_size(at(x, 0.24), vec2(4.0, 2.6)), CornerRadius::ZERO, Color32::WHITE);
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
        p.circle_filled(at(0.24, 0.5), 1.8, Color32::WHITE);
        p.rect_stroke(Rect::from_center_size(at(0.62, 0.5), vec2(r.width() * 0.5, r.height() * 0.36)), CornerRadius::same(3), w, StrokeKind::Middle);
    } else if has(&["package", "model", "profile"]) {
        // A folder.
        p.rect_stroke(Rect::from_min_max(at(0.2, 0.36), at(0.8, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        p.rect_stroke(Rect::from_min_max(at(0.2, 0.22), at(0.46, 0.36)), CornerRadius::ZERO, w, StrokeKind::Middle);
    } else if has(&["component"]) {
        p.rect_stroke(Rect::from_min_max(at(0.32, 0.2), at(0.8, 0.8)), CornerRadius::ZERO, w, StrokeKind::Middle);
        for y in [0.36, 0.6] {
            p.rect_filled(Rect::from_center_size(at(0.32, y), vec2(5.0, 2.6)), CornerRadius::ZERO, Color32::WHITE);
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
        p.text(c, Align2::CENTER_CENTER, letter, FontId::proportional(10.0), Color32::WHITE);
    }
}

/// A full-width, left-aligned list entry with a badge showing its diagram type, coloured by family.
fn list_row(ui: &mut egui::Ui, selected: bool, family: &str, kind: &str, text: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let dark = ui.visuals().dark_mode;
    let p = ui.painter();
    // The open diagram is a raised white row with a hairline border; others only tint on hover.
    if selected {
        p.rect(rect, CornerRadius::same(10), card_fill(dark), Stroke::new(1.0, card_line(dark)), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(10), ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let badge = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(18.0, 18.0));
    p.rect_filled(badge, CornerRadius::same(4), family_colour(family));
    paint_kind_glyph(p, badge, kind);
    let color = if selected { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(13.5), color, rect.width() - 56.0);
    let row = galley.rows.first().map(|r| r.text()).unwrap_or_default();
    let shown = if galley.rows.len() > 1 { format!("{}…", row.trim_end()) } else { text.to_string() };
    p.text(pos2(badge.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, shown, FontId::proportional(13.5), color);
    resp
}

/// Draws a tiny preview of an element for the palette.
fn paint_icon(painter: &egui::Painter, spec: &ElementSpec, r: Rect, pal: &Palette) {
    let mut items = vec![];
    let view = match spec.kind {
        Kind::Edge(_) => {
            // Tiny (not zero-sized) end shapes so the boundary maths stays finite.
            let dot = |id: u64, x: f32| Node { id, elem: "Gate".into(), name: String::new(), stereotype: String::new(), body: String::new(), doc: String::new(), rect: [x - 1.0, -1.0, 2.0, 2.0], fill: None, props: vec![] };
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
            let node = Node { id: 0, elem: spec.id.clone(), name: String::new(), stereotype: String::new(), body: String::new(), doc: String::new(), rect: [0.0, 0.0, spec.size.x, spec.size.y], fill: None, props: vec![] };
            let mut s = spec.clone();
            s.keyword = None;
            render::node_items(&node, &s, pal, &mut items);
            View { origin: r.center() - vec2(w, h) / 2.0, pan: Vec2::ZERO, zoom: w / spec.size.x }
        }
    };
    items.retain(|i| matches!(i, render::Item::Poly { .. }));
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
#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Prefs {
    dark: bool,
    show_grid: bool,
    snap: bool,
    show_props: bool,
    scroll_zooms: bool,
}

fn load_prefs() -> Prefs {
    config_dir()
        .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(name: &str) -> serde_json::Value {
        let text = include_str!("../mechanics.json");
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        v["values"].as_array().unwrap().iter().find(|x| x["name"] == name).unwrap()["value"].clone()
    }

    /// The constants the editor runs with are the ones written in mechanics.json.
    #[test]
    fn constants_match_the_mechanics_sheet() {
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
        assert_eq!(sheet("wheel_scroll_px").as_f64().unwrap() as f32, WHEEL_LINE_PX);
        let cat = Catalog::load();
        assert_eq!(sheet("diagram_types").as_u64().unwrap() as usize, cat.diagrams.len());
        assert_eq!(cat.spec("Class").size, vec2(80.0, 40.0));
        let event: Vec<f32> = sheet("event_default_size").as_str().unwrap().split('x').map(|v| v.parse().unwrap()).collect();
        for e in ["BPStartEvent", "BPIntermediateEvent", "BPEndEvent"] {
            assert_eq!(cat.spec(e).size, vec2(event[0], event[1]), "{e}");
        }
        assert!(!sheet("snap_to_grid_default").as_bool().unwrap() && !sheet("show_grid_default").as_bool().unwrap());
        // Use case details follow the original's template, in order, with its choice lists.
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
        let moved = render::edge_labels(d, d.edges.iter().find(|e| e.id == id).unwrap(), &cat).into_iter().find(|l| l.slot == 0).unwrap();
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
        let e = d.edges.iter().find(|e| e.id == id).unwrap();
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
        assert!(!app.snap && !app.show_grid, "the original starts with snapping and the grid off");
        app.snap = true;
        for i in 0..(UNDO_LIMIT + 15) {
            app.add_node("Class", pos2(13.0 + i as f32, 27.0));
        }
        assert_eq!(app.undo.len(), UNDO_LIMIT);
        let n = app.diagram().unwrap().nodes.last().unwrap();
        assert_eq!(n.rect[0] % GRID, 0.0);
        assert_eq!(n.rect[1] % GRID, 0.0);
        // A new class starts at the original's 80x40 and grows to fit its text.
        assert!(n.rect[2] >= 80.0 && n.rect[3] >= render::min_height(n, &app.cat.spec("Class")));
        let before = app.diagram().unwrap().nodes.len();
        app.do_undo();
        assert_eq!(app.diagram().unwrap().nodes.len(), before - 1);
    }
}

/// Whole-name match with `*` and `?`, ignoring case: the original's
/// `v.awq.b.a(String[], v.cor.sn)` turns `?` into `.` and `*` into `.*`, anchors both ends
/// unless the pattern starts or ends with `*`, and matches with `(?is)`.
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
    fn diagram_names_match_like_the_original() {
        assert!(name_matches("Checkout process", "checkout PROCESS"));
        assert!(!name_matches("Checkout", "Checkout process"));
        assert!(name_matches("Online shop*", "Online shop – classes"));
        assert!(name_matches("*use cases", "Shopper use cases"));
        assert!(name_matches("Shop?er*", "Shopper use cases"));
        assert!(!name_matches("Shop?er", "Shopper use cases"));
    }
}
