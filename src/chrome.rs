//! What stands around the board: a slim rail of icons with a compact list panel beside it on the
//! left, the properties bar at the left, the right or the bottom, and the breadcrumb and the zoom
//! on the board. The bars are solid, flat cards; the list panel and the properties bar are made
//! wider or narrower by dragging their inner edge.
//!
//! The rules the bars follow come from the original program: a hidden bar never opens because
//! the pointer passes over where it was, only from its icon or its shortcut; a bar glides to its
//! new place only while motion isn't reduced; and where the bars are is remembered.
use super::*;

/// How wide the rail is, and how wide the list panel and the properties bar are (and how tall the
/// properties bar is at the bottom of the board) until the person drags their edges.
const RAIL: f32 = 44.0;
pub(super) const PANEL: f32 = 196.0;
pub(super) const PROPS: f32 = 244.0;
pub(super) const PROPS_HEIGHT: f32 = 260.0;
/// The narrowest and the widest the list panel and the properties bar get, and the lowest and
/// the tallest the properties bar gets at the bottom.
const PANEL_RANGE: (f32, f32) = (160.0, 420.0);
const PROPS_RANGE: (f32, f32) = (220.0, 520.0);
const HEIGHT_RANGE: (f32, f32) = (140.0, 520.0);
/// How much of a bar's inner edge takes hold of it for resizing.
const EDGE_GRIP: f32 = 5.0;
/// How much of the board's height, from its bottom, drops the dragged properties bar there.
const BOTTOM_DROP: f32 = 0.22;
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
/// The room the breadcrumb takes on the top of the board, kept clear when the diagram is fitted.
pub(super) const CRUMB_ROOM: f32 = 52.0;

/// The rail is only as tall as its buttons need.
fn rail_height() -> f32 {
    RAIL_BUTTONS as f32 * (RAIL_BUTTON + RAIL_GAP) + RAIL_RULE + 2.0 * RAIL_PAD as f32
}

/// The sizes of the bars within what they allow: the list panel's width, the properties bar's
/// width and its height at the bottom. A size that is no number at all gets the usual one.
pub(super) fn bar_sizes(left: f32, props: f32, height: f32) -> (f32, f32, f32) {
    let within = |v: f32, (low, high): (f32, f32), usual: f32| if v.is_finite() { v.clamp(low, high) } else { usual };
    (within(left, PANEL_RANGE, PANEL), within(props, PROPS_RANGE, PROPS), within(height, HEIGHT_RANGE, PROPS_HEIGHT))
}

/// A bar dropped at a side is given at least its usual size there, and is never made smaller,
/// as the reference docks a pane: it only raises a docked width or height that is below what the
/// pane asks for (`v.axy.dg.a(String, Dimension)`).
pub(super) fn ensure_size(side: PropsSide, width: f32, height: f32) -> (f32, f32) {
    match side {
        PropsSide::Bottom => (width, height.max(PROPS_HEIGHT)),
        PropsSide::Left | PropsSide::Right => (width.max(PROPS), height),
    }
}

/// The edge of a card that resizes it.
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Left,
    Right,
    Top,
}

/// A bar beside the board: solid and flat, with a thin line around it.
fn card(dark: bool, side: i8, top: i8, bottom: i8) -> egui::Frame {
    egui::Frame::new().fill(theme::card_fill(dark)).stroke(Stroke::new(1.0, theme::card_rim(dark))).corner_radius(CARD_ROUND).inner_margin(egui::Margin { left: side, right: side, top, bottom })
}

/// A card over the board at `rect`. With an `edge`, a narrow strip along that edge can be
/// dragged to resize the card: its response comes back.
fn float_card(ctx: &egui::Context, id: &str, rect: Rect, frame: egui::Frame, edge: Option<Edge>, body: &mut dyn FnMut(&mut egui::Ui)) -> Option<egui::Response> {
    egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Background)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                body(ui)
            });
            let edge = edge?;
            // The strip lies inside the card, clear of its round corners; added last, it is
            // above whatever the card holds there.
            let (strip, line) = match edge {
                Edge::Left => (rect.with_max_x(rect.left() + EDGE_GRIP).shrink2(vec2(0.0, CARD_ROUND as f32)), [rect.left_top(), rect.left_bottom()]),
                Edge::Right => (rect.with_min_x(rect.right() - EDGE_GRIP).shrink2(vec2(0.0, CARD_ROUND as f32)), [rect.right_top(), rect.right_bottom()]),
                Edge::Top => (rect.with_max_y(rect.top() + EDGE_GRIP).shrink2(vec2(CARD_ROUND as f32, 0.0)), [rect.left_top(), rect.right_top()]),
            };
            let resp = ui.interact(strip, ui.scope_id().with("edge"), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(if edge == Edge::Top { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal });
                let inset = if edge == Edge::Top { vec2(CARD_ROUND as f32, 1.0) } else { vec2(1.0, CARD_ROUND as f32) };
                let along = |p: Pos2, sign: f32| if edge == Edge::Top { p + vec2(sign * inset.x, inset.y) } else { p + vec2(if edge == Edge::Left { inset.x } else { -inset.x }, sign * inset.y) };
                ui.painter().line_segment([along(line[0], 1.0), along(line[1], -1.0)], Stroke::new(2.0, if resp.dragged() { accent() } else { theme::edge(ui.visuals().dark_mode) }));
            }
            Some(resp)
        })
        .inner
}

/// A small solid pill over the board (the zoom, the breadcrumb).
fn chip_frame(dark: bool) -> egui::Frame {
    egui::Frame::new().fill(theme::card_fill(dark)).stroke(Stroke::new(1.0, theme::card_rim(dark))).corner_radius(10).inner_margin(egui::Margin::symmetric(4, 3))
}

impl App {
    /// Everything between the top bar and the status line: the bars keep their room beside the
    /// board, the board is painted, and the cards are drawn above it.
    pub(super) fn board_and_bars(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, wide: bool) {
        let dark = self.dark;
        // The board (grid and diagram) fills only what the bars leave; the slots hold their place.
        let mut board = ui.available_rect_before_wrap();
        let slot = |ui: &mut egui::Ui, id: &'static str, size: f32, at: Edge| {
            let panel = match at {
                Edge::Left => egui::Panel::left(id),
                Edge::Right => egui::Panel::right(id),
                Edge::Top => egui::Panel::bottom(id),
            };
            panel.show_separator_line(false).resizable(false).frame(egui::Frame::NONE).exact_size(size).show(ui, |ui| ui.allocate_space(ui.available_size())).response.rect
        };
        // A small window gets narrower bars than were asked for, so that the board keeps room.
        let panel_w = self.left_width.min((board.width() - 560.0).max(PANEL_RANGE.0));
        let props_w = self.props_width.min((board.width() - panel_w - 420.0).max(PROPS_RANGE.0));
        let props_h = self.props_height.min((board.height() * 0.6).max(HEIGHT_RANGE.0));
        // The rail always stands; the list panel beside it can be hidden.
        let left = slot(ui, "left", 10.0 + RAIL + if self.hide_left { 4.0 } else { 6.0 + panel_w + 4.0 }, Edge::Left);
        let free_left = ui.available_rect_before_wrap().left();
        // On narrow windows the properties only open for a selection, leaving room to draw.
        let props_open = !self.hide_right && (wide || self.show_props || !self.sel.is_empty());
        let side = self.props_side;
        if props_open && side == PropsSide::Left {
            slot(ui, "right-on-left", 2.0 + props_w + 6.0, Edge::Left);
        }
        let before_text = ui.available_rect_before_wrap().left();
        self.text_panel(ui);
        // The text pane is not a card: the board starts beside it when it is open.
        let after_text = ui.available_rect_before_wrap().left();
        let text_open = after_text > before_text + 0.5;
        if text_open {
            board.min.x = after_text;
        }
        if props_open && side == PropsSide::Right {
            slot(ui, "right", 4.0 + props_w + 10.0, Edge::Right);
        }
        if props_open && side == PropsSide::Bottom {
            slot(ui, "right-at-bottom", props_h + 8.0, Edge::Top);
        }
        let middle = ui.available_rect_before_wrap();
        let (top, bottom) = (board.top() + 10.0, board.bottom() - 2.0);

        // Where every card lies.
        let x = left.left() + 10.0;
        let rail = Rect::from_min_size(pos2(x, top), vec2(RAIL, rail_height().min(bottom - top)));
        let panel = (!self.hide_left).then(|| Rect::from_min_max(pos2(x + RAIL + 6.0, top), pos2(left.right() - 4.0, bottom)));
        // The properties stand at one side of the board or along its bottom, or wherever they
        // are dragged or still gliding to.
        let bottom_left = if text_open { after_text + 8.0 } else { free_left + 2.0 };
        let home = |at: PropsSide| match at {
            PropsSide::Left => Rect::from_min_max(pos2(free_left + 2.0, top), pos2(free_left + 2.0 + props_w, bottom)),
            PropsSide::Right => Rect::from_min_max(pos2(board.right() - 10.0 - props_w, top), pos2(board.right() - 10.0, bottom)),
            PropsSide::Bottom => Rect::from_min_max(pos2(bottom_left, bottom - props_h), pos2(board.right() - 10.0, bottom)),
        };
        let props = props_open.then(|| {
            let place = home(side);
            let now = ctx.input(|i| i.time);
            let glide = match self.props_slide {
                Some((from, since)) if self.motion() && now - since < SNAP_SECS => {
                    ctx.request_repaint();
                    (from - place.min) * (1.0 - ease_out_cubic(((now - since) / SNAP_SECS) as f32))
                }
                _ => {
                    self.props_slide = None;
                    Vec2::ZERO
                }
            };
            let mut at = place.translate(self.props_drag.unwrap_or(glide));
            // Picked up from the bottom it is carried as a small card, not as the whole strip.
            if self.props_drag.is_some() && side == PropsSide::Bottom {
                at.set_width(props_w);
            }
            self.props_at = at.min;
            let free = Rect::from_min_max(pos2(free_left, board.top()), board.max);
            self.props_target = match ctx.pointer_latest_pos().filter(|_| self.props_drag.is_some()) {
                Some(p) if p.y > free.bottom() - free.height() * BOTTOM_DROP => PropsSide::Bottom,
                Some(p) if p.x < free.center().x => PropsSide::Left,
                Some(_) => PropsSide::Right,
                None => side,
            };
            let ghost = (self.props_target != side).then(|| home(self.props_target));
            (at, ghost)
        });
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.canvas(ui));

        float_card(ctx, "rail-card", rail, card(dark, 4, RAIL_PAD, RAIL_PAD), None, &mut |ui| self.rail(ui));
        if let Some(r) = panel {
            let edge = float_card(ctx, "left-card", r, card(dark, 8, 10, 6), Some(Edge::Right), &mut |ui| self.list_panel(ui));
            if let Some(to) = self.edge_pull(edge, r.right(), false) {
                self.left_width = (to - r.left()).clamp(PANEL_RANGE.0, PANEL_RANGE.1);
            }
        }
        if let Some((at, ghost)) = props {
            // While it is dragged, an outline shows where it will snap to.
            if let Some(g) = ghost {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("props-ghost")));
                p.rect(g, CornerRadius::same(CARD_ROUND), accent().gamma_multiply(0.12), Stroke::new(1.5, accent()), StrokeKind::Inside);
            }
            // Its inner edge, the one towards the board, resizes it; not while it is carried.
            let inner = match side {
                PropsSide::Left => Edge::Right,
                PropsSide::Right => Edge::Left,
                PropsSide::Bottom => Edge::Top,
            };
            let still = self.props_drag.is_none() && self.props_slide.is_none();
            let edge = float_card(ctx, "right-card", at, card(dark, 14, 8, 6), still.then_some(inner), &mut |ui| self.props_card(ui));
            match side {
                PropsSide::Left => {
                    if let Some(to) = self.edge_pull(edge, at.right(), false) {
                        self.props_width = (to - at.left()).clamp(PROPS_RANGE.0, PROPS_RANGE.1);
                    }
                }
                PropsSide::Right => {
                    if let Some(to) = self.edge_pull(edge, at.left(), false) {
                        self.props_width = (at.right() - to).clamp(PROPS_RANGE.0, PROPS_RANGE.1);
                    }
                }
                PropsSide::Bottom => {
                    if let Some(to) = self.edge_pull(edge, at.top(), true) {
                        self.props_height = (at.bottom() - to).clamp(HEIGHT_RANGE.0, HEIGHT_RANGE.1);
                    }
                }
            }
        }
        self.crumb_chip(ctx, middle);
        self.zoom_pill(ctx, middle);
    }

    /// Where the pointer has pulled a card's edge to, while it is dragged: the place of the edge
    /// (`at`, across the screen or down it) follows the pointer from where it took hold.
    fn edge_pull(&mut self, edge: Option<egui::Response>, at: f32, down: bool) -> Option<f32> {
        let edge = edge?;
        let along = |p: Pos2| if down { p.y } else { p.x };
        if edge.drag_started() {
            self.edge_grab = edge.interact_pointer_pos().map_or(0.0, |p| at - along(p));
        }
        edge.dragged().then(|| edge.interact_pointer_pos().map(|p| along(p) + self.edge_grab)).flatten()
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

    /// The properties under a header with a grip: drag it across the board and it snaps to the
    /// left, the right or the bottom.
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
            self.props_drag = Some(self.props_drag.unwrap_or(Vec2::ZERO) + grip.drag_delta());
            self.props_slide = None;
        } else if grip.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if grip.drag_stopped() && self.props_drag.take().is_some() {
            self.props_side = self.props_target;
            (self.props_width, self.props_height) = ensure_size(self.props_side, self.props_width, self.props_height);
            // It glides from where it was let go to its place there.
            self.props_slide = self.motion().then(|| (self.props_at, ui.input(|i| i.time)));
        }
        grip.on_hover_text("Drag to the left, the right or the bottom of the board");
        let line = ui.available_rect_before_wrap();
        ui.painter().hline(line.x_range(), line.top() + 3.0, Stroke::new(1.0, hairline(dark)));
        ui.add_space(12.0);
        if self.props_side == PropsSide::Bottom && self.props_drag.is_none() {
            self.props_across(ui);
        } else {
            self.right_panel(ui);
        }
    }

    /// The properties along the bottom of the board: what is selected and the diagram's own
    /// settings stand side by side, each scrolling by itself, instead of under each other.
    fn props_across(&mut self, ui: &mut egui::Ui) {
        const GAP: f32 = 28.0;
        const COLUMN: f32 = 400.0;
        if self.diagram().is_none() {
            ui.label(RichText::new("No diagram open").weak());
            return;
        }
        let dark = self.dark;
        let selection = self.has_selection_properties();
        let size = vec2(((ui.available_width() - GAP) / 2.0).min(COLUMN), ui.available_height());
        let column = |ui: &mut egui::Ui, id: &str, body: &mut dyn FnMut(&mut egui::Ui)| {
            ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
                    body(ui);
                    ui.add_space(8.0);
                });
            });
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            column(ui, "props-first", &mut |ui| {
                if !self.selection_properties(ui) {
                    section(ui, "Diagram");
                    ui.add_space(4.0);
                    self.name_fields(ui);
                }
            });
            let (rule, _) = ui.allocate_exact_size(vec2(GAP, size.y), Sense::hover());
            if selection {
                ui.painter().vline(rule.center().x, rule.y_range(), Stroke::new(1.0, hairline(dark)));
            }
            column(ui, "props-second", &mut |ui| {
                if selection {
                    // Level with the heading of the selection, which stands in a taller row.
                    ui.add_space(10.0);
                    self.diagram_properties(ui, false);
                } else {
                    // Beside the names, under the room their heading takes.
                    ui.add_space(21.0);
                    self.diagram_settings(ui);
                }
            });
        });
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
