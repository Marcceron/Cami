//! Selection and sizing controls for a grid track next to the selected frame.

use egui::{Align2, Area, CornerRadius, Id, Order, Painter, Rect, Response, Sense, Shape, Stroke, Ui, vec2};
use figcraft_doc::{LayoutMode, NodeId, Sizing};
use figcraft_engine::ToolId;
use figcraft_geom::Point;

use crate::FigApp;
use crate::a11y::Tip;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct Track {
    pub doc: u64,
    pub frame: NodeId,
    pub columns: bool,
    pub index: usize,
}

impl Track {
    pub fn axis(self) -> &'static str {
        if self.columns { "columns" } else { "rows" }
    }

    pub fn select_label(self) -> String {
        let key = if self.columns { "Select column {number}" } else { "Select row {number}" };
        trf(key, &[("number", &(self.index + 1))])
    }

    fn sizing_label(self) -> String {
        let key = if self.columns { "Column {number} sizing" } else { "Row {number} sizing" };
        trf(key, &[("number", &(self.index + 1))])
    }

    pub(crate) fn move_label(self) -> String {
        let key = if self.columns { "Move column {number}" } else { "Move row {number}" };
        trf(key, &[("number", &(self.index + 1))])
    }
}

fn selection_id() -> Id {
    Id::unique("grid_track_selection")
}

#[derive(Clone, Copy)]
struct HoverTrack {
    track: Track,
    bounds: Rect,
    menus: Option<[Id; 2]>,
}

fn hover_id() -> Id {
    Id::unique("grid_track_hover")
}

fn hover_track(ctx: &egui::Context, doc: u64, frame: NodeId, columns: usize, rows: usize) -> Option<HoverTrack> {
    let hovered = ctx.data(|d| d.get_temp::<HoverTrack>(hover_id())).filter(|hover| {
        let track = hover.track;
        track.doc == doc
            && track.frame == frame
            && track.index < if track.columns { columns } else { rows }
            && (ctx.input(|i| i.pointer.primary_down() || i.pointer.hover_pos().is_some_and(|p| hover.bounds.expand(4.0).contains(p)))
                || hover.menus.is_some_and(|ids| ids.iter().any(|id| egui::Popup::is_id_open(ctx, *id))))
    });
    if hovered.is_none() {
        ctx.data_mut(|d| d.remove::<HoverTrack>(hover_id()));
    }
    hovered
}

fn notice_hover(ctx: &egui::Context, resp: &Response, track: Track, bounds: Rect) {
    if resp.hovered() && !ctx.input(|i| i.pointer.primary_down()) {
        ctx.data_mut(|d| d.insert_temp(hover_id(), HoverTrack { track, bounds, menus: None }));
        ctx.request_repaint();
    }
}

fn keep_hover(ctx: &egui::Context, track: Track, bounds: Rect, resp: &Response, handle: Option<&Response>) {
    ctx.data_mut(|d| {
        if d.get_temp::<HoverTrack>(hover_id()).is_some_and(|hover| hover.track == track) {
            let menu = egui::Popup::default_response_id(resp);
            let grip_menu = handle.map_or(menu, egui::Popup::default_response_id);
            d.insert_temp(hover_id(), HoverTrack { track, bounds, menus: Some([menu, grip_menu]) });
        }
    });
}

pub(crate) fn selected(ctx: &egui::Context) -> Option<Track> {
    ctx.data(|d| d.get_temp(selection_id()))
}

pub(crate) fn select(ctx: &egui::Context, track: Track) {
    ctx.data_mut(|d| d.insert_temp(selection_id(), track));
    ctx.request_repaint();
}

pub(crate) fn clear(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| {
        let has_track = d.get_temp::<Track>(selection_id()).is_some();
        d.remove::<Track>(selection_id());
        d.remove::<HoverTrack>(hover_id());
        has_track
    })
}

pub(crate) fn sizing_label(sizing: Sizing) -> (&'static str, Icon) {
    match sizing {
        Sizing::Fixed => (tr("Fixed"), Icon::Fixed),
        Sizing::Hug => (tr("Hug"), Icon::Hug),
        Sizing::Fill => (tr("Fill|sizing"), Icon::FillContainer),
    }
}

pub(crate) fn sizing_menu(app: &mut FigApp, resp: &egui::Response, track: Track, current: Sizing) {
    crate::right::menu_popup(resp).width(128.0).show(|ui| {
        for (mode, value) in [(Sizing::Fill, "fill"), (Sizing::Fixed, "fixed"), (Sizing::Hug, "hug")] {
            let (label, icon) = sizing_label(mode);
            if crate::right::menu_icon_item(ui, Some(icon), Some(mode == current), label, "") {
                app.run("layout.setTrack", serde_json::json!({"ids": [track.frame], "axis": track.axis(), "index": track.index, "sizing": value}));
                ui.close();
            }
        }
    });
}

pub(crate) fn move_to(app: &mut FigApp, ctx: &egui::Context, track: Track, to: usize) {
    if app.run("layout.moveTrack", serde_json::json!({"ids": [track.frame], "axis": track.axis(), "from": track.index, "to": to})).is_some() {
        select(ctx, Track { index: to, ..track });
    }
}

pub(crate) fn grip(ui: &Ui, rect: Rect, track: Track, enabled: bool, ink: egui::Color32) -> Response {
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let resp = ui.interact(rect, ui.scope_id().with(("grid_track_grip", track)), sense);
    let color = if enabled { ink } else { ink.gamma_multiply(0.5) };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(14.0, 14.0)), Icon::DragHandle, color);
    let _ = resp.clone().tip(track.move_label());
    if enabled {
        if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }
    resp
}

pub(crate) fn move_menu(app: &mut FigApp, resp: &Response, track: Track, count: usize) {
    if count < 2 {
        return;
    }
    crate::right::menu_popup(resp).width(134.0).show(|ui| {
        for (to, label) in
            [(track.index.checked_sub(1), tr("Move earlier")), ((track.index + 1 < count).then_some(track.index + 1), tr("Move later"))]
        {
            if let Some(to) = to
                && crate::right::menu_check(ui, false, label, "")
            {
                move_to(app, ui.ctx(), track, to);
                ui.close();
            }
        }
    });
}

/// Draw outside the content, using the grid's resolved track boundaries. These are independent
/// UI controls so selecting a track cannot start a frame or layer drag.
pub(super) fn show(app: &mut FigApp, ui: &Ui, painter: &Painter) {
    let ctx = ui.ctx();
    let Ok(ds) = app.session.ds() else { return };
    let [frame] = ds.selection.as_slice() else {
        clear(ctx);
        return;
    };
    let (frame, uid, doc) = (*frame, ds.uid, ds.doc.clone());
    let Some(layout) = doc.node(frame).and_then(|node| node.layout.as_ref()).filter(|l| l.mode == LayoutMode::Grid) else {
        clear(ctx);
        return;
    };
    if app.session.tool.tool != ToolId::Move || app.session.tool.busy() || app.ui.right_tab != crate::RightTab::Design {
        return;
    }
    let Some(geometry) = figcraft_layout::grid_geometry(&doc, frame) else { return };
    let selection = selected(ctx);
    let active = selection.filter(|track| {
        track.doc == uid && track.frame == frame && track.index < if track.columns { geometry.columns.len() } else { geometry.rows.len() }
    });
    if selection.is_some() && active.is_none() {
        clear(ctx);
    }
    let hovered = hover_track(ctx, uid, frame, geometry.columns.len(), geometry.rows.len());
    let editable = !crate::right::in_instance(ctx, &doc, &[frame]).any;
    let world = doc.world_transform(frame);
    let canvas = painter.clip_rect();
    let view = |x, y| {
        let page = world * Point::new(x, y);
        app.to_screen(page.x, page.y)
    };
    let Some((first_column, _)) = geometry.columns.first().copied() else { return };
    let Some((_, last_column)) = geometry.columns.last().copied() else { return };
    let Some((first_row, _)) = geometry.rows.first().copied() else { return };
    let Some((_, last_row)) = geometry.rows.last().copied() else { return };
    let accent = crate::theme::canvas_accent(ctx);
    let mut selected_button = None;
    let mut hover_button = None;
    for (columns, ranges, specs) in [(true, &geometry.columns, &layout.column_tracks), (false, &geometry.rows, &layout.row_tracks)] {
        for (index, &(start, end)) in ranges.iter().enumerate() {
            let track = Track { doc: uid, frame, columns, index };
            let on = active == Some(track);
            let expanded = on || hovered.is_some_and(|hover| hover.track == track);
            let (quad, anchor, axis_length) = if columns {
                let start_top = view(start, first_row);
                let end_top = view(end, first_row);
                ([start_top, end_top, view(end, last_row), view(start, last_row)], start_top.lerp(end_top, 0.5), start_top.distance(end_top))
            } else {
                let start_left = view(first_column, start);
                let end_left = view(first_column, end);
                (
                    [start_left, view(last_column, start), view(last_column, end), end_left],
                    start_left.lerp(end_left, 0.5),
                    start_left.distance(end_left),
                )
            };
            if on {
                painter.add(Shape::convex_polygon(quad.to_vec(), accent.gamma_multiply(0.12), Stroke::new(2.0, accent)));
            }
            if !on && axis_length < 17.0 {
                continue;
            }
            let sizing = specs.get(index).copied().unwrap_or_default().sizing;
            let button_size = if expanded { vec2(95.0, 21.0) } else { vec2(19.0, 18.0) };
            let origin = if columns {
                anchor - vec2(button_size.x / 2.0, button_size.y + 18.0)
            } else {
                anchor - vec2(button_size.x + 18.0, button_size.y / 2.0)
            };
            let bounds = Rect::from_min_size(origin, button_size);
            if expanded {
                // Keep the selected control reachable when the selected frame touches a panel.
                if canvas.shrink(4.0).contains(anchor) {
                    let pinned = bounds.translate(vec2(
                        origin.x.clamp(canvas.left() + 4.0, (canvas.right() - button_size.x - 4.0).max(canvas.left() + 4.0)) - origin.x,
                        origin.y.clamp(canvas.top() + 4.0, (canvas.bottom() - button_size.y - 4.0).max(canvas.top() + 4.0)) - origin.y,
                    ));
                    let control = Some((track, sizing, pinned, ranges));
                    if hovered.is_some_and(|hover| hover.track == track) {
                        hover_button = control;
                    } else {
                        selected_button = control;
                    }
                }
            } else if canvas.contains_rect(bounds) {
                let (resp, _) = button(ctx, track, sizing, bounds, false, true, 0);
                notice_hover(ctx, &resp, track, bounds);
            }
        }
    }
    if let Some((track, sizing, bounds, ranges)) = hover_button.or(selected_button) {
        let (resp, handle) = button(ctx, track, sizing, bounds, true, editable, ranges.len());
        keep_hover(ctx, track, bounds, &resp, handle.as_ref());
        if editable {
            if let Some(handle) = handle {
                let start = if track.columns { view(0.0, first_row) } else { view(first_column, 0.0) };
                let unit = if track.columns { view(1.0, first_row) } else { view(first_column, 1.0) } - start;
                let line = |at| {
                    if track.columns { [view(at, first_row), view(at, last_row)] } else { [view(first_column, at), view(last_column, at)] }
                };
                let drag_id = handle.id.with("track_reorder");
                if handle.drag_started() {
                    select(ctx, track);
                    ctx.data_mut(|d| d.insert_temp(drag_id, ()));
                }
                if ctx.data(|d| d.get_temp::<()>(drag_id)).is_some() {
                    let (pointer, down, released, cancel) = ctx.input_mut(|i| {
                        (
                            i.pointer.latest_pos(),
                            i.pointer.primary_down(),
                            i.pointer.primary_released(),
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                        )
                    });
                    if !cancel
                        && let Some(p) = pointer.filter(|p| canvas.contains(*p))
                        && unit.length_sq() > 0.0
                    {
                        let (a, b) = ranges[track.index];
                        let pos = (a + b) * 0.5 + f64::from((p - handle.rect.center()).dot(unit) / unit.length_sq());
                        let gap = ranges.partition_point(|(a, b)| (a + b) * 0.5 < pos);
                        let to = if gap > track.index { gap - 1 } else { gap };
                        if to != track.index {
                            let at = if to < track.index { ranges[to].0 } else { ranges[to].1 };
                            painter.line_segment(line(at), Stroke::new(3.0, accent));
                            if released {
                                move_to(app, ctx, track, to);
                            }
                        }
                    }
                    if cancel || !down {
                        ctx.data_mut(|d| d.remove::<()>(drag_id));
                    }
                }
                move_menu(app, &handle, track, ranges.len());
            }
            sizing_menu(app, &resp, track, sizing);
        }
    }
}

fn button(
    ctx: &egui::Context,
    track: Track,
    sizing: Sizing,
    bounds: Rect,
    active: bool,
    editable: bool,
    count: usize,
) -> (Response, Option<Response>) {
    Area::new(Id::unique(("canvas_grid_track", track, active)))
        .order(Order::Foreground)
        .fixed_pos(bounds.min)
        .constrain(false)
        .show(ctx, |ui| {
            let t = Tokens::get(ctx);
            let (whole, _) = ui.allocate_exact_size(bounds.size(), Sense::hover());
            let mut rect = whole;
            if active {
                rect.min.x += 22.0;
            }
            let resp = ui.interact(rect, ui.scope_id().with("track"), if editable { Sense::click() } else { Sense::hover() });
            let resp = resp.tip(if active { track.sizing_label() } else { track.select_label() });
            let p = ui.painter();
            let fill = if active {
                t.accent
            } else if resp.hovered() {
                t.hover
            } else {
                t.panel
            };
            let text = if active { t.accent_on } else { t.text };
            p.rect_filled(whole, CornerRadius::same(4), fill);
            if active {
                let (label, icon) = sizing_label(sizing);
                icons::paint(p, Rect::from_center_size(rect.left_center() + vec2(11.0, 0.0), vec2(12.0, 12.0)), icon, text);
                p.text(rect.left_center() + vec2(22.0, 0.0), Align2::LEFT_CENTER, label, regular(11.0), text);
                icons::paint(p, Rect::from_center_size(rect.right_center() - vec2(9.0, 0.0), vec2(10.0, 10.0)), Icon::Chevron, text);
            } else {
                p.text(rect.center(), Align2::CENTER_CENTER, (track.index + 1).to_string(), regular(10.0), text);
                if resp.clicked() {
                    select(ctx, track);
                }
            }
            let handle = active.then(|| {
                let grip_rect = Rect::from_min_max(whole.min, egui::pos2(rect.min.x, whole.bottom()));
                p.line_segment([grip_rect.right_top(), grip_rect.right_bottom()], Stroke::new(1.0, text.gamma_multiply(0.25)));
                grip(ui, grip_rect, track, editable && count > 1, text)
            });
            (resp, handle)
        })
        .inner
}
