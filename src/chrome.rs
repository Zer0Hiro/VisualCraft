//! What stands around the board: a slim rail of icons with a compact list panel beside it on the
//! left, the properties bar on either side, and the breadcrumb and the zoom floating on the board.
//!
//! The rules the bars follow come from the original program: a hidden bar never opens because
//! the pointer passes over where it was, only from its icon or its shortcut; a bar glides to its
//! new place only while motion isn't reduced; and where the bars are is remembered.
use super::*;

/// How wide the rail, the list panel and the properties bar are.
const RAIL: f32 = 44.0;
const PANEL: f32 = 196.0;
const PROPS: f32 = 244.0;
/// A button on the rail, the gap between two, and the room the rule between its two groups takes.
const RAIL_BUTTON: f32 = 34.0;
const RAIL_GAP: f32 = 4.0;
const RAIL_RULE: f32 = 9.0;
/// The room inside the rail above its first and below its last button.
const RAIL_PAD: i8 = 5;
/// How many buttons the rail holds: diagrams, shapes and find, then shortcuts and settings.
const RAIL_BUTTONS: usize = 5;
/// How long the properties bar takes to settle on the side it was dropped at, in seconds.
const SNAP_SECS: f64 = 0.2;
/// How far the zoom pill stands from the board's corner, and how tall it is.
const ZOOM_MARGIN: f32 = 12.0;
const ZOOM_HEIGHT: f32 = 34.0;
/// How far the minimap is lifted to stand clear of the zoom pill under it.
pub(super) const MINIMAP_LIFT: f32 = ZOOM_HEIGHT + 6.0;

/// The rail is only as tall as its buttons need.
fn rail_height() -> f32 {
    RAIL_BUTTONS as f32 * (RAIL_BUTTON + RAIL_GAP) + RAIL_RULE + 2.0 * RAIL_PAD as f32
}

fn card(dark: bool, side: i8, top: i8, bottom: i8) -> egui::Frame {
    egui::Frame::new().fill(theme::glass_fill(dark)).stroke(Stroke::new(1.0, theme::glass_rim(dark))).corner_radius(CARD_ROUND).shadow(theme::card_shadow(dark)).inner_margin(egui::Margin { left: side, right: side, top, bottom })
}

/// A glass card over the board at `rect`.
fn float_card(ctx: &egui::Context, id: &str, rect: Rect, frame: egui::Frame, dark: bool, body: &mut dyn FnMut(&mut egui::Ui)) {
    egui::Area::new(egui::Id::unique(id)).order(egui::Order::Background).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
        ui.set_min_size(rect.size());
        ui.set_max_size(rect.size());
        let sheen = ui.painter().add(egui::Shape::Noop);
        let shown = frame.show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            body(ui)
        });
        // Light falls on the top of the glass and fades out a little way down.
        let top = Rect::from_min_size(shown.response.rect.min, vec2(shown.response.rect.width(), 120.0f32.min(rect.height()))).shrink2(vec2(CARD_ROUND as f32, 1.0));
        let (lit, clear) = (Color32::from_white_alpha(theme::glass_sheen(dark)), Color32::TRANSPARENT);
        let mut mesh = egui::Mesh::default();
        for (at, colour) in [(top.left_top(), lit), (top.right_top(), lit), (top.left_bottom(), clear), (top.right_bottom(), clear)] {
            mesh.colored_vertex(at, colour);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().set(sheen, egui::Shape::mesh(mesh));
    });
}

/// A small solid pill over the board (the zoom, the breadcrumb).
fn chip_frame(dark: bool) -> egui::Frame {
    egui::Frame::new().fill(panel_fill(dark)).stroke(Stroke::new(1.0, theme::glass_rim(dark))).corner_radius(10).shadow(theme::card_shadow(dark)).inner_margin(egui::Margin::symmetric(4, 3))
}

impl App {
    /// Everything between the top bar and the status line: the bars keep their room beside the
    /// board, the board is painted, and the cards are drawn above it.
    pub(super) fn board_and_bars(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, wide: bool) {
        let dark = self.dark;
        // The board (grid and diagram) runs under the cards: the slots only hold their place.
        let mut board = ui.available_rect_before_wrap();
        let slot = |ui: &mut egui::Ui, id: &'static str, w: f32, left: bool| {
            let panel = if left { egui::Panel::left(id) } else { egui::Panel::right(id) };
            panel.show_separator_line(false).resizable(false).frame(egui::Frame::NONE).exact_size(w).show(ui, |ui| ui.allocate_space(ui.available_size())).response.rect
        };
        // The rail always stands; the list panel beside it can be hidden.
        let left = slot(ui, "left", 10.0 + RAIL + if self.hide_left { 4.0 } else { 6.0 + PANEL + 4.0 }, true);
        let free_left = ui.available_rect_before_wrap().left();
        // On narrow windows the properties only open for a selection, leaving room to draw.
        let props_open = !self.hide_right && (wide || self.show_props || !self.sel.is_empty());
        if props_open && self.props_left {
            slot(ui, "right-on-left", 2.0 + PROPS + 6.0, true);
        }
        let before_text = ui.available_rect_before_wrap().left();
        self.text_panel(ui);
        // The text pane is not a card: the board starts beside it when it is open.
        let after_text = ui.available_rect_before_wrap().left();
        if after_text > before_text + 0.5 {
            board.min.x = after_text;
        }
        if props_open && !self.props_left {
            slot(ui, "right", 4.0 + PROPS + 10.0, false);
        }
        let middle = ui.available_rect_before_wrap();
        let (top, bottom) = (board.top() + 10.0, board.bottom() - 2.0);

        // Where every card lies.
        let x = left.left() + 10.0;
        let rail = Rect::from_min_size(pos2(x, top), vec2(RAIL, rail_height().min(bottom - top)));
        let panel = (!self.hide_left).then(|| Rect::from_min_max(pos2(x + RAIL + 6.0, top), pos2(left.right() - 4.0, bottom)));
        // The properties stand at one side of the board, or wherever they are dragged or still
        // gliding to.
        let side = |on_left: bool| Rect::from_min_max(pos2(if on_left { free_left + 2.0 } else { board.right() - 10.0 - PROPS }, top), pos2(if on_left { free_left + 2.0 + PROPS } else { board.right() - 10.0 }, bottom));
        let props = props_open.then(|| {
            let home = side(self.props_left);
            let now = ctx.input(|i| i.time);
            let glide = match self.props_slide {
                Some((from, since)) if self.motion() && now - since < SNAP_SECS => {
                    ctx.request_repaint();
                    (from - home.left()) * (1.0 - ease_out_cubic(((now - since) / SNAP_SECS) as f32))
                }
                _ => {
                    self.props_slide = None;
                    0.0
                }
            };
            let at = home.translate(vec2(self.props_drag.unwrap_or(glide), 0.0));
            self.props_x = at.left();
            let free = Rect::from_min_max(pos2(free_left, board.top()), board.max);
            self.props_target_left = if self.props_drag.is_some() { at.center().x < free.center().x } else { self.props_left };
            let ghost = (self.props_target_left != self.props_left).then(|| side(self.props_target_left));
            (at, ghost)
        });
        // The cards are glass: the canvas softens what it paints under each of them.
        self.glass = [Some(rail), panel, props.map(|(at, _)| at)].into_iter().flatten().collect();
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.canvas(ui, board));

        float_card(ctx, "rail-card", rail, card(dark, 4, RAIL_PAD, RAIL_PAD), dark, &mut |ui| self.rail(ui));
        if let Some(r) = panel {
            float_card(ctx, "left-card", r, card(dark, 8, 10, 6), dark, &mut |ui| self.list_panel(ui));
        }
        if let Some((at, ghost)) = props {
            // While it is dragged, an outline shows the side it will snap to.
            if let Some(g) = ghost {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("props-ghost")));
                p.rect(g, CornerRadius::same(CARD_ROUND), accent().gamma_multiply(0.12), Stroke::new(1.5, accent()), StrokeKind::Inside);
            }
            float_card(ctx, "right-card", at, card(dark, 14, 8, 6), dark, &mut |ui| self.props_card(ui));
        }
        self.crumb_chip(ctx, middle);
        self.zoom_pill(ctx, middle);
    }

    /// Clicking a shape or a connector opens its properties, even when they were hidden.
    pub(super) fn open_props_for_selection(&mut self) {
        if self.sel != self.last_sel {
            if !self.sel.is_empty() {
                self.hide_right = false;
            }
            self.last_sel = self.sel.clone();
        }
    }

    /// The two layout icons on the top bar: show or hide the list panel and the properties.
    /// Laid out right to left.
    pub(super) fn layout_toggles(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 2.0;
        let (left_tip, right_tip) = (format!("Show or hide the sidebar ({})", self.keys.text(Action::Sidebar)), format!("Show or hide the properties ({})", self.keys.text(Action::Properties)));
        if icon_button(ui, Icon::PanelRight(!self.hide_right), true, &right_tip, None).clicked() {
            self.hide_right = !self.hide_right;
        }
        if icon_button(ui, Icon::PanelLeft(!self.hide_left), true, &left_tip, None).clicked() {
            self.hide_left = !self.hide_left;
        }
    }

    /// The slim rail. Its first icons choose what the panel beside it lists; shortcuts and
    /// settings come last, under a rule.
    fn rail(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = RAIL_GAP;
        for (tab, icon, tip) in [(LeftTab::Diagrams, Icon::Layers, "Diagrams"), (LeftTab::Shapes, Icon::Shapes, "Shapes and connectors")] {
            if rail_button(ui, icon, !self.hide_left && self.left_tab == tab, tip).clicked() {
                // The lit icon again folds the panel away, as the layout toggle does.
                self.hide_left = !self.hide_left && self.left_tab == tab;
                self.left_tab = tab;
            }
        }
        if rail_button(ui, Icon::Search, false, &format!("Find a shape, a detail or a diagram ({})", self.keys.text(Action::Find))).clicked() {
            self.open_find("");
        }
        let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), RAIL_RULE), Sense::hover());
        ui.painter().hline(rule.shrink2(vec2(8.0, 0.0)).x_range(), rule.center().y, Stroke::new(1.0, hairline(self.dark)));
        if rail_button(ui, Icon::Keyboard, false, &format!("Keyboard shortcuts ({})", self.keys.text(Action::Shortcuts))).clicked() {
            self.shortcuts_open = true;
        }
        if rail_button(ui, Icon::Gear, false, "Settings: theme (light or dark), grid, touchpad").clicked() {
            self.settings_open = !self.settings_open;
        }
    }

    /// A compact list of the diagrams or of the shapes, with a search on top.
    fn list_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let dark = self.dark;
        let diagrams = self.left_tab == LeftTab::Diagrams;
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            bold_label(ui, if diagrams { "Diagrams" } else { "Shapes" }, 15.0, ui.visuals().strong_text_color());
        });
        ui.add_space(6.0);
        if diagrams {
            hinted_search(ui, &mut self.diagram_query, "Search diagrams");
        } else {
            hinted_search(ui, &mut self.palette_query, "Search shapes");
        }
        ui.add_space(8.0);
        // Under the diagrams, one line to make a new one.
        let foot = if diagrams { 40.0 } else { 0.0 };
        let body = (ui.available_height() - foot).max(40.0);
        ui.allocate_ui(vec2(ui.available_width(), body), |ui| {
            ui.set_min_height(body);
            if diagrams {
                self.diagram_rows(ui, body);
            } else {
                self.shape_rows(ui);
            }
        });
        if diagrams {
            let line = ui.available_rect_before_wrap();
            ui.painter().hline(line.x_range(), line.top() + 2.0, Stroke::new(1.0, hairline(dark)));
            ui.add_space(8.0);
            let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            paint_glass(ui.painter(), row, theme::RADIUS, ui.ctx().animate_bool(resp.id, resp.hovered()), dark);
            let words = ui.painter().layout_no_wrap("New diagram".to_string(), FontId::proportional(13.0), muted(dark));
            let left = row.center().x - (words.size().x + 20.0) / 2.0;
            let end = left + words.size().x;
            ui.painter().galley(pos2(left, row.center().y - words.size().y / 2.0), words, muted(dark));
            draw_icon(ui.painter(), pos2(end + 14.0, row.center().y), Icon::Plus, muted(dark));
            if resp.on_hover_text(self.keys.text(Action::New)).clicked() {
                self.open_new_diagram();
            }
        }
    }

    /// The shapes of this diagram type (and, in a search, of the others), in their groups.
    fn palette_groups(&self) -> Option<Vec<(&'static str, Vec<String>)>> {
        let kind = self.diagram().map(|d| d.kind.clone())?;
        let q = self.palette_query.to_lowercase();
        let matches = |e: &String| q.is_empty() || self.cat.spec(e).label.to_lowercase().contains(&q) || e.to_lowercase().contains(&q);
        let own: Vec<String> = self.cat.diagram(&kind).map(|d| d.elements.clone()).unwrap_or_default();
        let mine: Vec<String> = own.iter().filter(|e| matches(e)).cloned().collect();
        // A search also finds shapes from every other diagram type, listed after this one's.
        let mut others: Vec<String> = vec![];
        if !q.is_empty() {
            others = self.cat.diagrams.iter().flat_map(|d| d.elements.iter()).filter(|e| !own.contains(e) && matches(e)).cloned().collect();
            others.sort();
            others.dedup();
        }
        let (nodes, edges): (Vec<String>, Vec<String>) = mine.into_iter().partition(|e| !self.cat.spec(e).is_edge());
        Some(vec![("Shapes", nodes), ("Connectors", edges), ("Other diagram types", others)])
    }

    /// Shapes as rows: a small picture and the whole name, in groups that fold.
    fn shape_rows(&mut self, ui: &mut egui::Ui) {
        let Some(groups) = self.palette_groups() else {
            ui.label(RichText::new("Create a diagram to start drawing").weak());
            return;
        };
        let dark = self.dark;
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("shape-rows").auto_shrink(false).show(ui, |ui| {
            let mut any = false;
            for (i, (title, group)) in groups.iter().enumerate() {
                if group.is_empty() {
                    continue;
                }
                any = true;
                if fold_header(ui, title, self.fold[i], group.len()).clicked() {
                    self.fold[i] = !self.fold[i];
                }
                if self.fold[i] {
                    continue;
                }
                for e in group {
                    let spec = self.cat.spec(e);
                    let active = matches!(&self.tool, Tool::Place(x) | Tool::Connect(x) if x == e);
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    let p = ui.painter();
                    if active {
                        p.rect_filled(rect, CornerRadius::same(theme::RADIUS), row_fill(dark));
                    } else {
                        paint_glass(p, rect, theme::RADIUS, ui.ctx().animate_bool(resp.id, resp.hovered()), dark);
                    }
                    let icon = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(22.0, 15.0));
                    let line = if active { accent() } else { icon_ink(dark) };
                    paint_icon(p, &spec, icon, &Palette::light(), Some((line, if active { row_fill(dark) } else { theme::picture_fill(dark) })));
                    let colour = if active { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
                    clipped_text(p, pos2(rect.left() + 40.0, rect.center().y), rect.right() - 8.0, &spec.label, 13.0, colour);
                    if resp.clicked() {
                        pick = Some(e.clone());
                    }
                }
                ui.add_space(6.0);
            }
            if !any {
                ui.label(RichText::new("No shapes match").weak());
            }
        });
        if let Some(e) = pick {
            self.pick_shape(e);
        }
    }

    /// The properties under a header with a grip: drag it across the board and it snaps to that
    /// side.
    fn props_card(&mut self, ui: &mut egui::Ui) {
        let dark = self.dark;
        let (rect, grip) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::drag());
        let p = ui.painter();
        draw_icon(p, pos2(rect.left() + 5.0, rect.center().y), Icon::Grip, muted(dark));
        p.text(pos2(rect.left() + 19.0, rect.center().y), Align2::LEFT_CENTER, "Properties", FontId::proportional(13.5), ui.visuals().strong_text_color());
        let button = Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(24.0, 24.0));
        let hide = ui.interact(button, grip.id.with("hide"), Sense::click());
        paint_glass(p, button, 6, ui.ctx().animate_bool(hide.id, hide.hovered()), dark);
        draw_icon(p, button.center(), Icon::Close, icon_ink(dark));
        if hide.on_hover_text(format!("Hide the properties ({})", self.keys.text(Action::Properties))).clicked() {
            self.hide_right = true;
        }
        if grip.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            self.props_drag = Some(self.props_drag.unwrap_or(0.0) + grip.drag_delta().x);
            self.props_slide = None;
        } else if grip.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if grip.drag_stopped() && self.props_drag.take().is_some() {
            self.props_left = self.props_target_left;
            // It glides from where it was let go to its place at that side.
            self.props_slide = self.motion().then(|| (self.props_x, ui.input(|i| i.time)));
        }
        grip.on_hover_text("Drag to the other side of the board");
        let line = ui.available_rect_before_wrap();
        ui.painter().hline(line.x_range(), line.top() + 3.0, Stroke::new(1.0, hairline(dark)));
        ui.add_space(12.0);
        self.right_panel(ui);
    }

    /// Where you are, centred on top of the board: the project, then the open diagram.
    fn crumb_chip(&mut self, ctx: &egui::Context, board: Rect) {
        let dark = self.dark;
        let Some((name, kind)) = self.diagram().map(|d| (d.name.clone(), d.kind.clone())) else { return };
        // Each name gets up to half of the room; with little room the chip is left out.
        let each = ((board.width() - 140.0) / 2.0).min(260.0);
        if each < 60.0 {
            return;
        }
        let project = self.project.name.clone();
        egui::Area::new(egui::Id::unique("crumb-chip")).order(egui::Order::Background).pivot(Align2::CENTER_TOP).fixed_pos(pos2(board.center().x, board.top() + 10.0)).show(ctx, |ui| {
            chip_frame(dark).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let words = |ui: &mut egui::Ui, text: String, colour: Color32| {
                        let galley = egui::WidgetText::from(RichText::new(text).size(13.0).color(colour)).into_galley(ui, Some(egui::TextWrapMode::Truncate), each, egui::TextStyle::Body);
                        let (r, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                        ui.painter().galley(r.min, galley, colour);
                    };
                    words(ui, project, muted(dark));
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
                    draw_icon(ui.painter(), r.center(), Icon::ChevronRight, muted(dark));
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    paint_kind_glyph(ui.painter(), r, &kind, icon_ink(dark));
                    words(ui, name, ui.visuals().strong_text_color());
                });
            });
        });
    }

    /// The zoom in the board's bottom right corner: out, the zoom itself (click for actual
    /// size), in. The minimap stands above it.
    fn zoom_pill(&mut self, ctx: &egui::Context, board: Rect) {
        let dark = self.dark;
        egui::Area::new(egui::Id::unique("zoom-pill")).order(egui::Order::Background).pivot(Align2::RIGHT_BOTTOM).fixed_pos(board.right_bottom() - Vec2::splat(ZOOM_MARGIN)).show(ctx, |ui| {
            chip_frame(dark).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let (pan, zoom) = self.view_state();
                    let text = |ui: &mut egui::Ui, label: String, tip: String| ui.add(egui::Button::new(RichText::new(label).size(13.0).color(ui.visuals().text_color())).frame_when_inactive(false).min_size(vec2(24.0, ZOOM_HEIGHT - 8.0))).on_hover_text(tip).clicked();
                    if text(ui, "−".into(), format!("Zoom out ({})", self.keys.text(Action::ZoomOut))) {
                        self.zoom_step(false);
                    }
                    if text(ui, format!("{}%", (zoom * 100.0) as i32), format!("Actual size ({})", self.keys.text(Action::ActualSize))) {
                        self.set_view_state(pan, 1.0);
                    }
                    if text(ui, "+".into(), format!("Zoom in ({})", self.keys.text(Action::ZoomIn))) {
                        self.zoom_step(true);
                    }
                });
            });
        });
    }
}

/// One line of text from `at` that ends in "…" before `right`.
fn clipped_text(p: &egui::Painter, at: Pos2, right: f32, text: &str, size: f32, colour: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), colour);
    job.wrap = egui::text::TextWrapping { max_width: (right - at.x).max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = p.layout_job(job);
    p.galley(at - vec2(0.0, galley.size().y / 2.0), galley, colour);
}

/// A diagram in the list: a picture of its type, then its name. The open diagram's row has a
/// soft fill. The picture stands on a round tile in its family's colour where the look has one.
pub(super) fn diagram_row(ui: &mut egui::Ui, selected: bool, kind: &str, text: &str, family: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let dark = ui.visuals().dark_mode;
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(theme::RADIUS), row_fill(dark));
    } else {
        paint_glass(p, rect, theme::RADIUS, ui.ctx().animate_bool(resp.id, resp.hovered()), dark);
    }
    let glyph = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    let colour = if selected { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    match theme::kind_tile(family, dark) {
        Some((tile, line)) => {
            p.circle_filled(glyph.center(), 11.5, tile);
            paint_kind_glyph(p, glyph.shrink(1.0), kind, line);
        }
        None => paint_kind_glyph(p, glyph, kind, if selected { colour } else { icon_ink(dark) }),
    }
    clipped_text(p, pos2(rect.left() + 38.0, rect.center().y), rect.right() - 8.0, text, 13.0, colour);
    resp
}

/// The heading of a group that folds: a chevron, its name, and how many it holds while folded.
fn fold_header(ui: &mut egui::Ui, text: &str, folded: bool, count: usize) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let dark = ui.visuals().dark_mode;
    let p = ui.painter();
    let grey = theme::mix(muted(dark), accent(), 0.35);
    draw_icon(p, pos2(rect.left() + 12.0, rect.center().y), if folded { Icon::ChevronRight } else { Icon::ChevronDown }, grey);
    let end = p.text(pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), grey);
    if folded {
        p.text(pos2(end.right() + 8.0, rect.center().y), Align2::LEFT_CENTER, count.to_string(), FontId::proportional(11.5), muted(dark));
    }
    resp
}

/// A button on the rail: a line drawing, on a soft tile when its panel is the one shown.
fn rail_button(ui: &mut egui::Ui, icon: Icon, active: bool, tip: &str) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), RAIL_BUTTON), Sense::click());
    let tile = Rect::from_center_size(rect.center(), vec2(RAIL_BUTTON.min(rect.width()), RAIL_BUTTON));
    let p = ui.painter();
    if active {
        p.rect_filled(tile, CornerRadius::same(8), row_fill(dark));
    } else {
        paint_glass(p, tile, 8, ui.ctx().animate_bool(resp.id, resp.hovered()), dark);
    }
    let pressed = resp.is_pointer_button_down_on();
    let c = tile.center() + if pressed { vec2(PRESS_SHIFT, PRESS_SHIFT) } else { Vec2::ZERO };
    draw_icon(p, c, icon, if active { ui.visuals().strong_text_color() } else { icon_ink(dark) });
    resp.on_hover_text(tip)
}

/// The search pill, with the key that jumps to it shown at its end while it is empty: "/"
/// typed anywhere but in a field puts the cursor here.
fn hinted_search(ui: &mut egui::Ui, text: &mut String, hint: &str) {
    let dark = ui.visuals().dark_mode;
    let empty = text.is_empty();
    let typing = ui.ctx().egui_wants_keyboard_input();
    let r = search_field(ui, text, hint);
    if !typing && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if t == "/"))) {
        r.request_focus();
    }
    if empty && !r.has_focus() {
        let key = Rect::from_center_size(pos2(r.rect.right() - 17.0, r.rect.center().y), vec2(18.0, 18.0));
        ui.painter().rect(key, CornerRadius::same(5), theme::glass_hover(dark), Stroke::new(1.0, hairline(dark)), StrokeKind::Inside);
        ui.painter().text(key.center(), Align2::CENTER_CENTER, "/", FontId::proportional(11.5), muted(dark));
    }
}
