//! The text editor pane: the open diagram as Mermaid or PlantUML beside the canvas, kept in
//! step both ways. Typing redraws the diagram a moment later; drawing rewrites the text.
//! `interop::live` does the reading and writing; this is the pane, its timing and its colours.

use super::*;
use crate::interop::live::{self, Lang, TextError};
use egui::text::{LayoutJob, TextFormat};
use std::ops::Range;

/// How long typing rests before the diagram follows, in seconds.
const DEBOUNCE: f64 = 0.3;
/// A rest this long ends a run of typing: what comes after is another undo step.
const BURST_REST: f64 = 2.0;
const HEADER: f32 = 44.0;
const FOOTER: f32 = 30.0;
const MIN_WIDTH: f32 = 330.0;
const MAX_WIDTH: f32 = 760.0;
pub(super) const DEFAULT_WIDTH: f32 = 400.0;

pub(super) struct TextPane {
    pub open: bool,
    pub width: f32,
    pub lang: Lang,
    text: String,
    /// The diagram (by id) and language the text is written for.
    shown: Option<(u64, Lang)>,
    /// That diagram as the text last agreed with it, to notice changes made elsewhere.
    seen: Option<Diagram>,
    error: Option<TextError>,
    /// When the text was last typed in, while the diagram hasn't followed yet.
    edited_at: Option<f64>,
    /// The diagram already changed in this run of typing, so its undo step is taken.
    burst: bool,
    typed_at: f64,
    focused: bool,
    /// Put the cursor in the editor at the next frame.
    grab_focus: bool,
}

impl TextPane {
    pub fn new() -> Self {
        TextPane { open: false, width: DEFAULT_WIDTH, lang: Lang::default(), text: String::new(), shown: None, seen: None, error: None, edited_at: None, burst: false, typed_at: 0.0, focused: false, grab_focus: false }
    }

    /// A width from settings, kept within what the pane allows.
    pub fn set_width(&mut self, w: f32) {
        self.width = if w.is_finite() { w.clamp(MIN_WIDTH, MAX_WIDTH) } else { DEFAULT_WIDTH };
    }
}

impl App {
    /// Open the pane in a language given by name (the `--text-pane` argument).
    pub fn open_text_pane(&mut self, lang: &str) {
        self.text.lang = if lang.to_ascii_lowercase().starts_with('p') { Lang::PlantUml } else { Lang::Mermaid };
        self.text.open = true;
    }

    /// Show or hide the pane (Ctrl T). Text still waiting to be read is read first.
    pub(super) fn toggle_text_pane(&mut self) {
        if self.text.open {
            self.text_apply();
            self.text.shown = None;
        } else {
            self.text.grab_focus = true;
        }
        self.text.open = !self.text.open;
    }

    /// The pane, as a panel between the sidebar and the canvas.
    pub(super) fn text_panel(&mut self, ui: &mut egui::Ui) {
        if !self.text.open {
            return;
        }
        let frame = egui::Frame::new().fill(panel_fill(self.dark));
        let room = (ui.ctx().content_rect().width() - 520.0).max(MIN_WIDTH);
        let shown = egui::Panel::left("text-pane").show_separator_line(true).frame(frame).default_size(self.text.width).min_size(MIN_WIDTH).max_size(MAX_WIDTH.min(room)).show(ui, |ui| self.text_pane_ui(ui));
        // The width is remembered once the edge is let go.
        if !ui.input(|i| i.pointer.any_down()) {
            self.text.set_width(shown.response.rect.width().round());
        }
    }

    /// Bring the text and the diagram in step, at time `now`: write the text again when the
    /// diagram changed elsewhere, and read typed text once it has rested.
    fn text_sync(&mut self, now: f64) -> Option<f64> {
        let lang = self.text.lang;
        let here = self.diagram().map(|d| (d.id, lang));
        if self.text.shown != here {
            // Another diagram or language: what was typed for the last one is read first.
            self.text_apply();
        } else if self.text.edited_at.is_some_and(|t| now - t >= DEBOUNCE) {
            self.text_apply();
        }
        if !self.text.focused || now - self.text.typed_at > BURST_REST {
            self.text.burst = false;
        }
        let Some(d) = self.project.diagrams.get(self.current) else {
            self.text.shown = None;
            return None;
        };
        let stale = self.text.seen.as_ref() != Some(d);
        let idle = self.text.edited_at.is_none() && self.text.error.is_none();
        if self.text.shown != here || (stale && (!self.text.focused || idle)) {
            self.text.text = if live::supports(d, lang, &self.cat) { live::write(d, lang, &self.cat) } else { String::new() };
            self.text.seen = Some(d.clone());
            self.text.shown = here;
            self.text.error = None;
            self.text.edited_at = None;
            self.text.burst = false;
        }
        self.text.edited_at.map(|t| (DEBOUNCE - (now - t)).max(0.0))
    }

    /// Read the pane's text into the diagram it was written for. A whole run of typing is one
    /// undo step; text that can't be read leaves the diagram alone and names its line.
    fn text_apply(&mut self) {
        self.text.edited_at = None;
        let Some((id, lang)) = self.text.shown else { return };
        let Some(at) = self.project.diagrams.iter().position(|d| d.id == id) else { return };
        let d = self.project.diagrams[at].clone();
        if !live::supports(&d, lang, &self.cat) {
            return;
        }
        let project = &mut self.project;
        match live::apply(&d, &self.text.text, lang, &self.cat, &mut || project.new_id()) {
            Err(e) => self.text.error = Some(e),
            Ok(None) => self.text.error = None,
            Ok(Some(new)) => {
                self.text.error = None;
                if !self.text.burst {
                    self.checkpoint();
                    self.text.burst = true;
                }
                if at == self.current {
                    self.sel.retain(|s| new.node(*s).is_some() || new.edges.iter().any(|e| e.id == *s));
                    self.editing = None;
                }
                self.text.seen = Some(new.clone());
                self.project.diagrams[at] = new;
            }
        }
    }

    fn text_pane_ui(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark;
        let now = ui.input(|i| i.time);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let width = ui.available_width();
        let rule = |ui: &mut egui::Ui| {
            let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
            ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, hairline(dark)));
        };

        // The header: the title, then from the right: close, copy, the language.
        let mut close = false;
        let mut copy = false;
        let mut lang = self.text.lang;
        ui.allocate_ui_with_layout(vec2(width, HEADER), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(14.0);
            bold_label(ui, "Text editor", 14.0, ink(dark));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                close = glyph_button(ui, Glyph::Close, "Close the text editor").clicked();
                ui.add_space(2.0);
                copy = glyph_button(ui, Glyph::Copy, "Copy the text").clicked();
                ui.add_space(8.0);
                segmented(ui, &mut lang);
            });
        });
        rule(ui);
        if lang != self.text.lang {
            self.text_apply();
            self.text.lang = lang;
        }
        if let Some(wait) = self.text_sync(now) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait + 0.01));
        }
        if copy && !self.text.text.is_empty() {
            ui.ctx().copy_text(self.text.text.clone());
            self.status = format!("Copied the {} text", lang.label());
        }
        if close {
            self.toggle_text_pane();
            return;
        }

        let Some(d) = self.diagram() else {
            note(ui, dark, "No diagram open", "Pick a diagram on the left to see it as text.");
            return;
        };
        if !live::supports(d, lang, &self.cat) {
            let other = Lang::ALL.into_iter().find(|l| *l != lang && live::supports(d, *l, &self.cat));
            let what = kind_sentence(&d.kind);
            let body = match other {
                Some(o) => format!("{} has no way to describe this {}, but {} does.", lang.label(), what.to_lowercase(), o.label()),
                None => format!("This {} can only be drawn. Class, sequence, state, entity relationship and mind map diagrams can be written as text too.", what.to_lowercase()),
            };
            note(ui, dark, "Not available as text", &body);
            if let Some(o) = other {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    if ui.button(format!("Switch to {}", o.label())).clicked() {
                        self.text.lang = o;
                    }
                });
            }
            return;
        }

        let height = (ui.available_height() - FOOTER - 1.0).max(60.0);
        let mut text = std::mem::take(&mut self.text.text);
        let error_line = self.text.error.as_ref().map(|e| e.line);
        let grab = std::mem::take(&mut self.text.grab_focus);
        let (mut changed, mut focused) = (false, false);
        ui.allocate_ui_with_layout(vec2(width, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::both().id_salt("text-pane-scroll").auto_shrink(false).show(ui, |ui| {
                (changed, focused) = editor(ui, &mut text, lang, dark, error_line, grab);
            });
        });
        self.text.text = text;
        self.text.focused = focused;
        if changed {
            self.text.edited_at = Some(now);
            self.text.typed_at = now;
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE + 0.01));
        }

        rule(ui);
        let red = error_ink(dark);
        let lines = self.text.text.lines().count();
        let fill = if self.text.error.is_some() { red.gamma_multiply(if dark { 0.16 } else { 0.08 }) } else { Color32::TRANSPARENT };
        egui::Frame::new().fill(fill).show(ui, |ui| {
            ui.allocate_ui_with_layout(vec2(width, FOOTER), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(14.0);
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.add_space(8.0);
                match &self.text.error {
                    Some(e) => {
                        ui.painter().circle_filled(dot.center(), 3.5, red);
                        ui.label(RichText::new(format!("Line {}", e.line)).size(12.5).color(red));
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(RichText::new(&e.message).size(12.5).color(ink(dark))).truncate()).on_hover_text(format!("{}\nThe diagram stays as it was until the text reads again.", e.message));
                    }
                    None => {
                        let waiting = self.text.edited_at.is_some();
                        ui.painter().circle_filled(dot.center(), 3.5, if waiting { muted(dark) } else { keyword_ink(dark) });
                        ui.label(RichText::new(if waiting { "Reading…" } else { "In step with the diagram" }).size(12.5).color(muted(dark)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(14.0);
                            ui.label(RichText::new(format!("{lines} lines")).size(12.5).color(muted(dark)));
                        });
                    }
                }
            });
        });
    }
}

/// The editor itself: line numbers, then the coloured text. Says whether the text changed and
/// whether the cursor is in it.
fn editor(ui: &mut egui::Ui, text: &mut String, lang: Lang, dark: bool, error_line: Option<usize>, grab: bool) -> (bool, bool) {
    let font = FontId::monospace(13.0);
    let (row, digit) = ui.fonts_mut(|f| (f.row_height(&font), f.glyph_width(&font, '0')));
    let count = text.split('\n').count().max(1);
    let gutter_width = 14.0 + digit * (count.to_string().len().max(2) as f32) + 12.0;
    let top = 10.0;
    let room = ui.available_height();
    let clip = ui.clip_rect();
    let mut out = (false, false);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let band = ui.painter().add(egui::Shape::Noop);
        let (gutter, _) = ui.allocate_exact_size(vec2(gutter_width, (count as f32 * row + 2.0 * top).max(room)), Sense::hover());
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            let job = highlight(buf.as_str(), lang, dark, &font);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let rows = ((room - 2.0 * top) / row).floor().max(4.0) as usize;
        let shown = egui::TextEdit::multiline(text)
            .id(egui::Id::unique("text-pane-editor"))
            .frame(egui::Frame::NONE)
            .font(font.clone())
            .desired_width(f32::INFINITY)
            .desired_rows(rows)
            .margin(egui::Margin { left: 0, right: 16, top: top as i8, bottom: top as i8 })
            .lock_focus(true)
            .layouter(&mut layouter)
            .show(ui);
        if grab {
            shown.response.request_focus();
        }
        out = (shown.response.changed(), shown.response.has_focus());

        // Line numbers beside their rows (lines never wrap, so a row is a line).
        let step = shown.galley.size().y / shown.galley.rows.len().max(1) as f32;
        let y0 = shown.galley_pos.y;
        let cursor_line = shown.cursor_range.filter(|_| out.1).map(|c| text.chars().take(c.primary.index.into()).filter(|ch| *ch == '\n').count() + 1);
        let painter = ui.painter();
        let first = (((clip.top() - y0) / step).floor().max(0.0)) as usize;
        let last = ((((clip.bottom() - y0) / step).ceil()).max(0.0) as usize).min(count);
        for line in first + 1..=last {
            let y = y0 + (line - 1) as f32 * step;
            let colour = if Some(line) == error_line {
                error_ink(dark)
            } else if Some(line) == cursor_line {
                ink(dark)
            } else {
                muted(dark).gamma_multiply(0.75)
            };
            painter.text(pos2(gutter.right() - 12.0, y + step / 2.0), Align2::RIGHT_CENTER, line, font.clone(), colour);
        }
        // The line that can't be read: a soft red band right across, and a bar at the edge.
        if let Some(line) = error_line.filter(|l| *l <= count) {
            let y = y0 + (line - 1) as f32 * step;
            let across = Rect::from_min_max(pos2(gutter.left(), y), pos2(clip.right().max(shown.response.rect.right()), y + step));
            let red = error_ink(dark);
            let bar = Rect::from_min_size(across.min, vec2(2.0, step));
            painter.set(band, egui::Shape::Vec(vec![egui::Shape::rect_filled(across, CornerRadius::ZERO, red.gamma_multiply(if dark { 0.22 } else { 0.11 })), egui::Shape::rect_filled(bar, CornerRadius::ZERO, red)]));
        }
    });
    out
}

/// A friendly word where the editor would be.
fn note(ui: &mut egui::Ui, dark: bool, title: &str, body: &str) {
    ui.add_space(28.0);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width() - 24.0);
            // A sheet of text with a pencilled-out line.
            let (r, _) = ui.allocate_exact_size(vec2(34.0, 40.0), Sense::hover());
            let w = Stroke::new(1.5, muted(dark));
            ui.painter().rect_stroke(r.shrink(1.0), CornerRadius::same(5), w, StrokeKind::Inside);
            for (i, len) in [16.0, 20.0, 11.0].into_iter().enumerate() {
                let y = r.top() + 12.0 + 8.0 * i as f32;
                ui.painter().line_segment([pos2(r.left() + 8.0, y), pos2(r.left() + 8.0 + len, y)], w);
            }
            ui.add_space(14.0);
            bold_label(ui, title, 15.0, ink(dark));
            ui.add_space(6.0);
            ui.label(RichText::new(body).size(13.5).color(muted(dark)));
        });
    });
}

/// The language switch: two words in one outlined box, the chosen one filled.
fn segmented(ui: &mut egui::Ui, lang: &mut Lang) {
    let dark = ui.visuals().dark_mode;
    let font = FontId::proportional(12.5);
    // Laid out right to left, so the last language comes first.
    let cells: Vec<(Lang, Arc<egui::Galley>)> = Lang::ALL.iter().rev().map(|l| (*l, ui.painter().layout_no_wrap(l.label().to_string(), font.clone(), ink(dark)))).collect();
    let total: f32 = cells.iter().map(|(_, g)| g.size().x + 22.0).sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total + 4.0, 28.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(7), canvas_fill(dark), Stroke::new(1.0, hairline(dark)), StrokeKind::Inside);
    let mut x = rect.right() - 2.0;
    for (l, galley) in cells {
        let w = galley.size().x + 22.0;
        let cell = Rect::from_min_max(pos2(x - w, rect.top() + 2.0), pos2(x, rect.bottom() - 2.0));
        x -= w;
        let resp = ui.interact(cell, egui::Id::unique(("text-pane-lang", l.label())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            *lang = l;
        }
        let chosen = *lang == l;
        if chosen {
            ui.painter().rect(cell, CornerRadius::same(5), panel_fill(dark), Stroke::new(1.0, if dark { Color32::from_rgb(70, 77, 91) } else { Color32::from_rgb(209, 213, 219) }), StrokeKind::Inside);
        }
        let colour = if chosen { ink(dark) } else if resp.hovered() { icon_ink(dark) } else { muted(dark) };
        ui.painter().galley_with_override_text_color(cell.center() - galley.size() / 2.0, galley, colour);
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Copy,
    Close,
}

/// A small square button with a drawn picture, like the ones in the top bar.
fn glyph_button(ui: &mut egui::Ui, glyph: Glyph, tip: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let w = Stroke::new(1.5, icon_ink(dark));
    let c = rect.center();
    match glyph {
        Glyph::Copy => {
            // Two sheets, one over the other.
            let back = Rect::from_min_size(c + vec2(-6.0, -6.5), vec2(8.5, 10.0));
            let front = Rect::from_min_size(c + vec2(-2.5, -3.0), vec2(8.5, 10.0));
            p.rect_stroke(back, CornerRadius::same(2), w, StrokeKind::Middle);
            let under = if resp.hovered() { ui.visuals().widgets.hovered.weak_bg_fill } else { panel_fill(dark) };
            p.rect(front, CornerRadius::same(2), under, w, StrokeKind::Middle);
        }
        Glyph::Close => {
            p.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], w);
            p.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], w);
        }
    }
    resp.on_hover_text(tip)
}

// ----- colours ------------------------------------------------------------------

fn error_ink(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(248, 113, 113)
    } else {
        Color32::from_rgb(220, 38, 38)
    }
}

fn keyword_ink(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(94, 200, 188)
    } else {
        accent()
    }
}

/// What a piece of the text is, for its colour.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok {
    Plain,
    Keyword,
    Arrow,
    Str,
    Comment,
    /// `<<interface>>` and the like.
    Mark,
    Punct,
}

fn tok_colour(t: Tok, dark: bool) -> Color32 {
    let pick = |light: (u8, u8, u8), night: (u8, u8, u8)| {
        let (r, g, b) = if dark { night } else { light };
        Color32::from_rgb(r, g, b)
    };
    match t {
        Tok::Plain => ink(dark),
        Tok::Keyword => keyword_ink(dark),
        Tok::Arrow => pick((124, 58, 237), (178, 152, 255)),
        Tok::Str => pick((180, 83, 9), (235, 176, 104)),
        Tok::Comment => pick((156, 163, 175), (104, 112, 126)),
        Tok::Mark => pick((37, 99, 235), (122, 170, 255)),
        Tok::Punct => muted(dark),
    }
}

const MERMAID_WORDS: &[&str] = &[
    "classDiagram", "sequenceDiagram", "stateDiagram", "erDiagram", "mindmap", "flowchart", "graph", "class", "direction", "participant", "actor", "note", "Note", "loop", "alt", "else", "opt", "par", "and", "end", "state", "subgraph",
    "namespace", "activate", "deactivate", "autonumber", "title", "root",
];
const PLANTUML_WORDS: &[&str] = &[
    "class", "interface", "enum", "abstract", "entity", "struct", "annotation", "package", "namespace", "actor", "participant", "boundary", "control", "database", "collections", "queue", "usecase", "component", "node", "cloud", "folder",
    "frame", "rectangle", "artifact", "storage", "state", "note", "title", "skinparam", "hide", "show", "left", "top", "together", "activate", "deactivate", "alt", "else", "opt", "loop", "par", "end", "group", "return", "object", "card",
    "agent", "file", "circle", "to", "bottom", "right", "direction",
];
/// Words that open a block of other statements, not of members.
const GROUPS: &[&str] = &["package", "namespace", "state", "node", "folder", "frame", "cloud", "rectangle", "component", "subgraph", "database", "together", "box", "loop", "alt", "opt", "par", "group"];

/// The pieces of one line. `members` says the line sits inside a class's or entity's braces,
/// where words are names and types, never statements.
fn tokens(line: &str, lang: Lang, members: bool) -> Vec<(Range<usize>, Tok)> {
    let trimmed = line.trim_start();
    let comment = match lang {
        Lang::Mermaid => trimmed.starts_with("%%"),
        Lang::PlantUml => trimmed.starts_with('\'') || trimmed.starts_with("/'"),
    };
    if comment {
        return vec![(0..line.len(), Tok::Comment)];
    }
    if matches!(trimmed.trim_end(), "---" | "--" | "..") {
        return vec![(0..line.len(), Tok::Punct)];
    }
    let words = match lang {
        Lang::Mermaid => MERMAID_WORDS,
        Lang::PlantUml => PLANTUML_WORDS,
    };
    let b = line.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = vec![];
    let mut push = |r: Range<usize>, t: Tok| match out.last_mut() {
        Some((last, lt)) if *lt == t && last.end == r.start => last.end = r.end,
        _ => out.push((r, t)),
    };
    let word_char = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    // Words so far were all statements: `abstract class` is two of them.
    let mut leading = true;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b'\t' {
            push(i..i + 1, Tok::Plain);
            i += 1;
        } else if c == b'"' {
            let end = line[i + 1..].find('"').map_or(line.len(), |e| i + e + 2);
            push(i..end, Tok::Str);
            leading = false;
            i = end;
        } else if c == b':' && !members {
            // After the colon comes a label: free words.
            push(i..i + 1, Tok::Punct);
            push(i + 1..line.len(), Tok::Plain);
            i = line.len();
        } else if let Some(end) = mark_at(line, i) {
            push(i..end, Tok::Mark);
            leading = false;
            i = end;
        } else if let Some(end) = arrow_at(b, i).filter(|_| !members) {
            push(i..end, Tok::Arrow);
            leading = false;
            i = end;
        } else if word_char(c) || c == b'@' {
            let mut end = i + 1;
            while end < b.len() && (word_char(b[end]) || (b[end] == b'-' && line[end..].starts_with("-v2"))) {
                end += 1;
            }
            let w = &line[i..end];
            let key = !members && (w.starts_with('@') || (leading && words.contains(&w.split('-').next().unwrap_or(w))) || matches!(w, "as" | "extends" | "implements"));
            leading &= key;
            push(i..end, if key { Tok::Keyword } else { Tok::Plain });
            i = end;
        } else {
            let punct = matches!(c, b'{' | b'}' | b'(' | b')' | b'[' | b']' | b',' | b';' | b':') || (members && leading && matches!(c, b'+' | b'-' | b'#' | b'~'));
            leading = false;
            let end = i + line[i..].chars().next().map_or(1, char::len_utf8);
            push(i..end, if punct { Tok::Punct } else { Tok::Plain });
            i = end;
        }
    }
    out
}

/// `<<word>>` starting at `i`: where it ends.
fn mark_at(line: &str, i: usize) -> Option<usize> {
    let inner = line[i..].strip_prefix("<<")?;
    let end = inner.find(">>")?;
    let name = &inner[..end];
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | ','))).then_some(i + end + 4)
}

/// An arrow starting at `i` (`-->`, `..|>`, `*--`, `||--o{`, `->>`): where it ends.
fn arrow_at(b: &[u8], i: usize) -> Option<usize> {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    let at = |j: usize| b.get(j).copied().unwrap_or(b' ');
    let mut j = i;
    // The end by the first shape: a head, a diamond, crow's feet.
    while j < i + 3 && matches!(at(j), b'<' | b'|' | b'*' | b'}' | b'o' | b'x') {
        if matches!(at(j), b'o' | b'x') && (j > 0 && word(b[j - 1]) || !matches!(at(j + 1), b'-' | b'.' | b'|' | b'{')) {
            return None;
        }
        j += 1;
    }
    let line_starts = |j: usize| matches!((at(j), at(j + 1)), (b'-', b'-') | (b'.', b'.') | (b'-', b'>') | (b'=', b'=') | (b'-', b')') | (b'-', b'x'));
    if !line_starts(j) || (at(j) == b'-' && at(j + 1) == b'x' && word(at(j + 2))) {
        return None;
    }
    while matches!(at(j), b'-' | b'.' | b'=') && j < b.len() {
        j += 1;
    }
    // The end by the second shape.
    while j < b.len() && matches!(b[j], b'>' | b'|' | b'*' | b'{' | b')' | b'o' | b'x' | b'+') {
        if matches!(b[j], b'o' | b'x') && word(at(j + 1)) {
            break;
        }
        j += 1;
    }
    Some(j)
}

/// The text with its colours, one row to a line.
fn highlight(text: &str, lang: Lang, dark: bool, font: &FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let format = |t: Tok| TextFormat { font_id: font.clone(), color: tok_colour(t, dark), italics: t == Tok::Comment, ..Default::default() };
    // Mermaid's front matter (`---`, `title: Name`, `---`) at the very top.
    let mut front = lang == Lang::Mermaid && text.trim_start().starts_with("---");
    let mut started = false;
    // Open braces, each a block of members or of statements.
    let mut blocks: Vec<bool> = vec![];
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let t = body.trim();
        if front {
            if t == "---" {
                front = !started;
                started = true;
                job.append(body, 0.0, format(Tok::Punct));
            } else if let Some(colon) = body.find(':') {
                job.append(&body[..colon], 0.0, format(Tok::Keyword));
                job.append(&body[colon..colon + 1], 0.0, format(Tok::Punct));
                job.append(&body[colon + 1..], 0.0, format(Tok::Plain));
            } else {
                job.append(body, 0.0, format(Tok::Plain));
            }
        } else {
            let members = blocks.last().copied().unwrap_or(false) && !t.starts_with('}');
            for (r, tok) in tokens(body, lang, members) {
                job.append(&body[r], 0.0, format(tok));
            }
            if t.starts_with('}') {
                blocks.pop();
            }
            if t.ends_with('{') {
                let first = t.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
                blocks.push(!GROUPS.contains(&first));
            }
        }
        if line.len() > body.len() {
            job.append("\n", 0.0, format(Tok::Plain));
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str, lang: Lang, members: bool) -> Vec<(&str, Tok)> {
        tokens(line, lang, members).into_iter().filter(|(r, _)| !line[r.clone()].trim().is_empty()).map(|(r, t)| (line[r].trim(), t)).collect()
    }

    #[test]
    fn lines_are_coloured_by_what_they_say() {
        use Tok::*;
        assert_eq!(kinds("    class Book {", Lang::Mermaid, false), [("class", Keyword), ("Book", Plain), ("{", Punct)]);
        assert_eq!(kinds("Member \"1\" --> \"*\" Book : borrows a", Lang::PlantUml, false), [("Member", Plain), ("\"1\"", Str), ("-->", Arrow), ("\"*\"", Str), ("Book", Plain), (":", Punct), ("borrows a", Plain)]);
        assert_eq!(kinds("Book ..|> Lendable", Lang::Mermaid, false), [("Book", Plain), ("..|>", Arrow), ("Lendable", Plain)]);
        assert_eq!(kinds("BOOK ||--o{ LOAN : has", Lang::Mermaid, false), [("BOOK", Plain), ("||--o{", Arrow), ("LOAN", Plain), (":", Punct), ("has", Plain)]);
        assert_eq!(kinds("Order o-- Item", Lang::Mermaid, false), [("Order", Plain), ("o--", Arrow), ("Item", Plain)]);
        assert_eq!(kinds("Alice->>Bob: Hi", Lang::Mermaid, false), [("Alice", Plain), ("->>", Arrow), ("Bob", Plain), (":", Punct), ("Hi", Plain)]);
        assert_eq!(kinds("%% a remark", Lang::Mermaid, false), [("%% a remark", Comment)]);
        assert_eq!(kinds("' a remark", Lang::PlantUml, false), [("' a remark", Comment)]);
        assert_eq!(kinds("@startuml", Lang::PlantUml, false), [("@startuml", Keyword)]);
        assert_eq!(kinds("abstract class Shape", Lang::PlantUml, false), [("abstract", Keyword), ("class", Keyword), ("Shape", Plain)]);
        assert_eq!(kinds("stateDiagram-v2", Lang::Mermaid, false), [("stateDiagram-v2", Keyword)]);
        assert_eq!(kinds("<<interface>> Lendable", Lang::Mermaid, false), [("<<interface>>", Mark), ("Lendable", Plain)]);
        // Inside a class, `title` is a member and `-` a visibility, not a statement or an arrow.
        assert_eq!(kinds("  -title: String", Lang::Mermaid, true), [("-", Punct), ("title", Plain), (":", Punct), ("String", Plain)]);
        // Every byte of a line lands in exactly one piece.
        for line in ["Zoë --> Ünïcode : ça va", "a -x b", "x--y", "[*] --> Idle", "class \"unfinished"] {
            let t = tokens(line, Lang::Mermaid, false);
            assert_eq!(t.first().map(|(r, _)| r.start), Some(0), "{line}");
            assert_eq!(t.last().map(|(r, _)| r.end), Some(line.len()), "{line}");
            assert!(t.windows(2).all(|w| w[0].0.end == w[1].0.start), "{line}");
        }
    }

    /// The pane's own bookkeeping: typing follows after a rest, a run of typing is one undo
    /// step, a bad line is kept out of the diagram, and drawing rewrites the text.
    #[test]
    fn typing_updates_the_diagram_as_one_undo_step() {
        let mut app = App::new(None, None);
        app.current = app.project.diagrams.iter().position(|d| d.kind == "Class Diagram").unwrap();
        app.text.open = true;
        app.text.focused = true;
        assert_eq!(app.text_sync(0.0), None);
        let original = app.text.text.clone();
        assert!(original.starts_with("---\ntitle:"), "{original}");
        let before = app.diagram().unwrap().clone();
        let name = before.nodes[0].name.clone();
        let undo = app.undo.len();

        // Two edits in one run: the diagram follows each after the rest, with one undo step.
        let mut now = 1.0;
        for new in ["Renamed", "RenamedAgain"] {
            app.text.text = original.replace(&name, new);
            app.text.edited_at = Some(now);
            app.text.typed_at = now;
            assert!(app.text_sync(now + 0.1).is_some_and(|wait| wait > 0.15));
            assert_ne!(app.diagram().unwrap().nodes[0].name, new);
            assert_eq!(app.text_sync(now + DEBOUNCE), None);
            assert_eq!(app.diagram().unwrap().nodes[0].name, new);
            now += 0.5;
        }
        assert_eq!(app.undo.len(), undo + 1);
        assert_eq!(app.diagram().unwrap().nodes[0].rect, before.nodes[0].rect);

        // A line that can't be read: its number is kept, the diagram and the text stay.
        let good = app.diagram().unwrap().clone();
        let typed = format!("{}oops what\n", app.text.text);
        app.text.text = typed.clone();
        app.text.edited_at = Some(now);
        app.text_sync(now + 1.0);
        assert_eq!(app.text.error.as_ref().map(|e| e.line), Some(typed.lines().count()));
        assert!(*app.diagram().unwrap() == good);
        assert_eq!(app.text.text, typed);

        // Undo outside the pane puts the old name back in the text, and clears the error.
        app.text.focused = false;
        app.do_undo();
        app.text_sync(now + 2.0);
        assert_eq!(app.text.text, original);
        assert!(app.text.error.is_none());
        // After a rest, typing again is a new undo step.
        app.text.focused = true;
        app.text.text = original.replace(&name, "Third");
        app.text.edited_at = Some(now + 10.0);
        app.text.typed_at = now + 10.0;
        app.text_sync(now + 11.0);
        assert_eq!(app.undo.len(), undo + 1);
        assert_eq!(app.diagram().unwrap().nodes[0].name, "Third");
    }
}
