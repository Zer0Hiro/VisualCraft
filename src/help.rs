//! The Help menu and its small windows: a quick guide, what can be drawn, opened and written,
//! and what VisualCraft is.
use super::*;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The window of the Help menu that is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Topic {
    Guide,
    Formats,
    About,
}

/// The quick guide: what to do, and how.
const GUIDE: [(&str, &str); 7] = [
    ("Add a shape", "Click a shape in the Shapes list on the left, then click the board where it should go. Hold Shift while clicking to place several."),
    ("Connect two shapes", "Click a connector in the Shapes list, then drag from one shape to the other."),
    ("Edit text", "Double-click a shape or a connector and type, or select it and press F2. Everything else about it is in Properties."),
    ("Move and resize", "Drag a shape to move it and its handles to resize it. Drag over the empty board to select several; the arrow keys nudge the selection."),
    ("Look around", "Scroll to move over the board, or drag with the middle button or with Space held. Ctrl + scroll or a pinch zooms; the pill in the corner shows the zoom."),
    ("Arrange the window", "Drag the inner edge of the list or of Properties to resize it. Drag Properties by its grip to the left, the right or the bottom. The two icons at the top right hide and show the bars."),
    ("Save and export", "File > Save keeps the whole project in one .vcraft file. File > Export writes the open diagram as a picture, a PDF or text for other tools."),
];

impl App {
    /// Opens a window of the Help menu by its name (for `--help-window` pictures).
    pub fn open_help(&mut self, name: &str) -> bool {
        self.help_open = match name.to_ascii_lowercase().as_str() {
            "guide" => Some(Topic::Guide),
            "formats" => Some(Topic::Formats),
            "about" => Some(Topic::About),
            _ => None,
        };
        self.help_open.is_some()
    }

    pub(super) fn help_menu(&mut self, ui: &mut egui::Ui) {
        for (label, topic) in [("Quick guide…", Topic::Guide), ("Diagram types and file formats…", Topic::Formats)] {
            if ui.button(label).clicked() {
                self.help_open = Some(topic);
                ui.close();
            }
        }
        if ui.add(egui::Button::new("Keyboard shortcuts…").shortcut_text(self.keys.text(Action::Shortcuts))).clicked() {
            self.shortcuts_open = true;
            ui.close();
        }
        ui.separator();
        for (label, page, tip) in [("Report a problem…", "issues", "Opens the list of known problems in your browser, where you can add yours"), ("What's new…", "releases", "Opens the notes of every release in your browser")] {
            if ui.button(label).on_hover_text(tip).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{REPOSITORY}/{page}")));
                ui.close();
            }
        }
        if ui.button("Check for updates").on_hover_text("The answer appears in the line at the bottom of the window").clicked() {
            self.check_for_updates(ui.ctx());
            ui.close();
        }
        ui.separator();
        if ui.button("About VisualCraft").clicked() {
            self.help_open = Some(Topic::About);
            ui.close();
        }
    }

    /// Looks for a newer release now, and says what came of it in the status line even when
    /// there is nothing new. A download or an installed update is left alone.
    fn check_for_updates(&mut self, ctx: &egui::Context) {
        use crate::update::State;
        self.update_asked = true;
        let busy = self.update.as_ref().is_some_and(|u| matches!(u.state(), State::Checking | State::Downloading(_) | State::Installed(_)));
        if !busy && !cfg!(test) && self.screenshot_path.is_none() {
            self.update = Some(crate::update::Updater::start(ctx));
        }
    }

    /// The open window of the Help menu, if any.
    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        let Some(topic) = self.help_open else { return };
        let (title, width) = match topic {
            Topic::Guide => ("Quick guide", 420.0),
            Topic::Formats => ("Diagram types and file formats", 560.0),
            Topic::About => ("About VisualCraft", 320.0),
        };
        let mut open = true;
        let shown = egui::Window::new(title).id(egui::Id::unique("help-window")).open(&mut open).fade_in(false).fade_out(false).collapsible(false).resizable(false).default_width(width).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.set_width(width);
            match topic {
                Topic::Guide => self.guide(ui),
                Topic::Formats => self.formats(ui),
                Topic::About => self.about(ui),
            }
        });
        if let Some(shown) = shown {
            self.fade_in(ctx, "help", shown.response.layer_id);
        }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.help_open = None;
        }
    }

    fn guide(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark;
        for (i, (what, how)) in GUIDE.iter().enumerate() {
            if i > 0 {
                ui.add_space(8.0);
            }
            bold_label(ui, what, 14.0, ink(dark));
            ui.label(RichText::new(*how).size(13.0).color(theme::body_ink(dark)));
        }
        ui.add_space(10.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Save {}  ·  Undo {}  ·  Find {}", self.keys.text(Action::Save), self.keys.text(Action::Undo), self.keys.text(Action::Find))).size(12.5).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("All shortcuts…").clicked() {
                    self.shortcuts_open = true;
                    self.help_open = None;
                }
            });
        });
    }

    /// What can be drawn, opened and written, read from the catalog and the converters, so the
    /// window never promises more than the program does.
    fn formats(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark;
        let line = |ui: &mut egui::Ui, what: &str, text: String| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (r, _) = ui.allocate_exact_size(vec2(176.0, 18.0), Sense::hover());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, what, FontId::proportional(13.0), muted(dark));
                ui.add(egui::Label::new(RichText::new(text).size(13.0).color(theme::body_ink(dark))).wrap());
            });
        };
        egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
            section(ui, "Files");
            ui.add_space(2.0);
            let labels = |formats: &[interop::Format]| formats.iter().map(|f| f.label()).collect::<Vec<_>>().join(", ");
            let code = interop::code::Lang::ALL.map(|l| l.label()).join(", ");
            line(ui, "Projects", format!("Saved as .{FILE_EXTENSION}: every diagram of a project in one file."));
            line(ui, "File > Open", labels(&interop::Format::OPEN));
            line(ui, "File > Export", format!("Picture (PNG), Drawing (SVG), PDF, VPP project (.vpp), {}", labels(&interop::Format::EXPORT)));
            line(ui, "Source code", format!("Classes are read from and written as {code} (File > Import from code, Export to code)."));
            line(ui, "Text editor", format!("The open diagram as Mermaid or PlantUML text, editable both ways ({}).", self.keys.text(Action::TextPane)));
            ui.add_space(10.0);
            section(ui, "Diagram types");
            ui.add_space(2.0);
            for family in &self.cat.families {
                let names: Vec<&str> = self.cat.diagrams.iter().filter(|d| &d.family == family).map(|d| d.name.strip_suffix(" Diagram").unwrap_or(&d.name)).collect();
                line(ui, family, names.join(", "));
            }
            ui.add_space(4.0);
        });
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark;
        ui.vertical_centered(|ui| {
            ui.add_space(10.0);
            let (logo, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            paint_logo(ui.painter(), logo, dark);
            ui.add_space(8.0);
            ui.label(RichText::new("VisualCraft").size(20.0).color(ink(dark)));
            ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(13.0).weak());
            ui.add_space(8.0);
            ui.label(RichText::new(env!("CARGO_PKG_DESCRIPTION")).size(13.0).color(theme::body_ink(dark)));
            ui.add_space(10.0);
            ui.hyperlink_to(RichText::new(REPOSITORY.trim_start_matches("https://")).size(13.0), REPOSITORY);
            ui.add_space(10.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Help windows open by name, and the links of the menu lead to the project's own pages.
    #[test]
    fn help_windows_have_names() {
        let mut app = App::new(None, None);
        assert!(app.open_help("About") && app.help_open == Some(Topic::About));
        assert!(app.open_help("guide") && app.help_open == Some(Topic::Guide));
        assert!(app.open_help("formats") && app.help_open == Some(Topic::Formats));
        assert!(!app.open_help("nothing") && app.help_open.is_none());
        assert_eq!(REPOSITORY, "https://github.com/Zer0Hiro/VisualCraft");
    }

    /// Asking for the update check is remembered, so its answer is told; tests never go online.
    #[test]
    fn asking_for_updates_is_answered() {
        let mut app = App::new(None, None);
        assert!(!app.update_asked);
        app.check_for_updates(&egui::Context::default());
        assert!(app.update_asked && app.update.is_none());
    }
}
