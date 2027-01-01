//! The Design panel's layout section: auto layout direction and wrap, W/H with their sizing (Fixed /
//! Hug / Fill) and min/max limits, alignment, fixed or auto gaps, padding, the settings popover off
//! the gap row (strokes in layout, canvas stacking, text baselines), grid tracks, a grid child's
//! cell, spans and alignment in its cell, and clip content. Everything goes through `node.set`
//! props or `layout.*` commands.

use std::sync::Arc;

use egui::{Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use figcraft_doc::{AutoLayout, CellAlign, ContentAlign, CrossAlign, Document, LayoutMode, MainAlign, Node, NodeId, NodeKind, Sizing};
use serde_json::json;

use crate::FigApp;
use crate::a11y::Tip;
use crate::canvas::grid_tracks::{self, Track};
use crate::i18n::{tr, tr_noop, trf};
use crate::icons::{self, Icon};
use crate::right::{block, common, menu_icon_item, menu_popup, row};
use crate::theme::{ACCENT, Tokens, regular};
use crate::widgets::{self, FIELD_H, FieldEdit, Lead};

const GRID_TRACKS_OPENER: &str = "grid_tracks_opener";

fn parent_of(doc: &Document, id: NodeId) -> Option<&Node> {
    doc.node(id).and_then(|n| n.parent).and_then(|p| doc.node(p))
}

/// A sizing mode's name, in the panel and on the canvas's size label. "Fill" here is the sizing
/// (fill the container), not the paint.
pub(crate) fn sizing_name(s: Sizing) -> &'static str {
    if s == Sizing::Fill { tr("Fill|sizing") } else { tr(s.label()) }
}

/// Show selection sizing and layout controls; offer Add only when every selected container has
/// no auto layout and the selection is editable outside an instance.
pub fn layout_section(app: &mut FigApp, ui: &mut Ui, doc: &Arc<Document>, sel: &[NodeId]) {
    let ids = sel.to_vec();
    let frames = crate::selection_cache::every(doc, sel, |n| n.kind.is_frame_like());
    let layout_containers = crate::selection_cache::every(doc, sel, |n| n.kind.is_frame_like() || matches!(n.kind, NodeKind::Group));
    let no_al = !sel.is_empty() && crate::selection_cache::every(doc, sel, |n| n.layout.is_none());
    let al = common(doc, sel, |n| n.layout.clone());
    let has_al = matches!(al, Some(Some(_)));
    let title = if has_al { tr("Auto layout") } else { tr("Layout") };
    // An instance's auto layout is its main's (only padding, gap and alignment are its own); the
    // layers inside it override their size and resizing, not their place in the layout.
    let facts = crate::right::in_instance(ui.ctx(), doc, sel);
    let (in_instance, nested) = (facts.any, facts.nested);
    let btns: Vec<(Icon, &str)> = if in_instance {
        vec![]
    } else if layout_containers && no_al {
        vec![(Icon::Plus, crate::shortcuts::tip(tr("Add auto layout"), "layout.add"))]
    } else if has_al {
        vec![(Icon::Minus, crate::shortcuts::tip(tr("Remove auto layout"), "layout.remove"))]
    } else {
        vec![]
    };
    let compact_grid = app.ui.studio_chrome && sel.len() == 1 && frames && no_al && !in_instance;
    let mut btns = btns;
    if compact_grid {
        btns.insert(0, (Icon::FitContents, crate::shortcuts::tip(tr("Fit to contents"), "object.resizeToFit")));
        btns.insert(1, (Icon::ViewGrid, tr("Create grid")));
    }
    let (action, header, folded) = widgets::inspector_header(app, ui, "layout", title, &btns, false);
    if folded {
        return;
    }
    if compact_grid {
        let popup = egui::Popup::menu(&header).width(206.).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let popup = if action == Some(1) { popup.open_memory(Some(egui::SetOpenCommand::Bool(true))) } else { popup.open_memory(None) };
        popup.show(|ui| grid_picker(app, ui, sel[0], None, header.id));
    }
    if compact_grid && action == Some(0) {
        app.run("object.resizeToFit", json!({"ids": sel}));
    } else if action == Some(if compact_grid { 2 } else { 0 }) {
        app.run(if has_al { "layout.remove" } else { "layout.add" }, json!({"ids": ids}));
    }
    let from_main = tr("In an instance, this comes from the main component");
    if let Some(Some(l)) = &al {
        ui.add_enabled_ui(!in_instance, |ui| direction(app, ui, &ids, l)).response.on_disabled_hover_text(from_main);
    }
    dimensions(app, ui, doc, sel, has_al, nested, from_main);
    if let Some(Some(l)) = &al {
        alignment(app, ui, &ids, l);
        spacing(app, ui, &ids, l);
    }
    if let [id] = sel
        && frames
        && !compact_grid
        && !in_instance
    {
        let grid = al.as_ref().and_then(Option::as_ref).filter(|layout| layout.mode == LayoutMode::Grid);
        row(ui, 36.0, |ui| {
            let count = grid.map(|l| format!("{} × {}", l.grid_columns, l.grid_rows));
            let picker = widgets::button(ui, count.as_deref().unwrap_or(tr("Create grid")), false, true);
            if let Some(count) = &count {
                crate::a11y::button(&picker, &trf("Grid dimensions {size}", &[("size", count)]));
            }
            if grid.is_some() {
                let open = widgets::button(ui, tr("Edit grid tracks"), false, true);
                if open.clicked() {
                    open_track_editor(app, ui, *id, open.id);
                }
            }
            menu_popup(&picker)
                .width(206.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| grid_picker(app, ui, *id, grid, picker.id));
        });
    }
    crate::selection_spacing::panel(app, ui, sel);
    let grid_parent = sel.iter().all(|i| parent_of(doc, *i).and_then(|p| p.layout.as_ref()).is_some_and(|l| l.mode == LayoutMode::Grid));
    if grid_parent && common(doc, sel, |n| n.child_layout.absolute) == Some(false) {
        ui.add_enabled_ui(!nested, |ui| grid_cell(app, ui, doc, sel)).response.on_disabled_hover_text(from_main);
    }
    if frames {
        let clip = common(doc, sel, |n| n.clip);
        row(ui, 32.0, |ui| {
            let clicked = if app.ui.studio_chrome {
                let t = Tokens::get(ui.ctx());
                let (rect, resp) = ui.allocate_exact_size(vec2(136., 26.), Sense::click());
                crate::a11y::checkbox_tri(&resp, tr("Clip content"), clip);
                let track = Rect::from_center_size(pos2(rect.left() + 14., rect.center().y), vec2(28., 17.));
                let on = clip == Some(true);
                ui.painter().rect_filled(track, 9, if on { t.selected_row } else { t.field });
                ui.painter().circle_filled(track.center() + vec2(if on { 6. } else { -6. }, 0.), 6.5, if on { t.accent } else { t.icon_secondary });
                ui.painter().text(pos2(rect.left() + 37., rect.center().y), Align2::LEFT_CENTER, tr("Clip content"), regular(11.), t.text);
                resp.clicked()
            } else {
                widgets::checkbox(ui, clip.unwrap_or(false), tr("Clip content"))
            };
            if clicked {
                app.set_props(&ids, json!({"clip": !clip.unwrap_or(false)}));
            }
        });
    }
}

fn open_track_editor(app: &mut FigApp, ui: &Ui, id: NodeId, opener: Id) {
    if let Ok(ds) = app.session.ds() {
        app.ui.grid_tracks = Some((ds.uid, id));
        ui.ctx().data_mut(|data| data.insert_temp(Id::unique(GRID_TRACKS_OPENER), opener));
        ui.ctx().request_repaint();
    }
}

fn grid_picker(app: &mut FigApp, ui: &mut Ui, id: NodeId, grid: Option<&AutoLayout>, opener: Id) {
    const COLUMNS: u32 = 8;
    const ROWS: u32 = 12;
    let (columns, rows) = grid.map_or((2, 2), |l| (l.grid_columns, l.grid_rows));
    let size = |new_columns, new_rows| {
        let mut props = serde_json::Map::new();
        if grid.is_none() {
            props.insert("layout".into(), json!("grid"));
        }
        if grid.is_none() || new_columns != columns {
            props.insert("gridColumns".into(), json!(new_columns));
        }
        if grid.is_none() || new_rows != rows {
            props.insert("gridRows".into(), json!(new_rows));
        }
        json!({"ids": [id], "props": props})
    };
    let width = (ui.available_width() - 8.0) / 2.0;
    ui.horizontal(|ui| {
        let count = |v: f64| v.round().clamp(1.0, figcraft_layout::MAX_TRACKS as f64) as u32;
        let e = widgets::number_field(
            ui,
            Id::unique(("grid_picker_columns", id)),
            Lead::Icon(Icon::LayoutH, tr("Columns")),
            Some(f64::from(columns)),
            "",
            width,
            1.0,
        );
        app.field_run(e, "node.set", |v| size(count(v), rows));
        let e = widgets::number_field(
            ui,
            Id::unique(("grid_picker_rows", id)),
            Lead::Icon(Icon::LayoutV, tr("Rows")),
            Some(f64::from(rows)),
            "",
            width,
            1.0,
        );
        app.field_run(e, "node.set", |v| size(columns, count(v)));
    });
    ui.add_space(6.0);
    let pitch = (ui.available_width() / COLUMNS as f32).min(20.0);
    let (r, resp) = ui.allocate_exact_size(vec2(pitch * COLUMNS as f32, pitch * ROWS as f32), Sense::click());
    let resp = resp.tip(tr("Choose grid dimensions"));
    let target = resp.hover_pos().filter(|&position| r.contains(position)).map(|position| {
        let offset = (position - r.min) / pitch;
        ((offset.x as u32 + 1).min(COLUMNS), (offset.y as u32 + 1).min(ROWS))
    });
    let (shown_columns, shown_rows) = target.unwrap_or((columns, rows));
    let t = Tokens::get(ui.ctx());
    for y in 0..ROWS {
        for x in 0..COLUMNS {
            let cell = Rect::from_min_size(r.min + vec2(x as f32 * pitch, y as f32 * pitch), vec2(pitch - 3.0, pitch - 3.0));
            let active = x < shown_columns && y < shown_rows;
            ui.painter().rect_filled(cell, CornerRadius::same(3), if active { t.selected_row } else { t.field });
            if active {
                ui.painter().rect_stroke(cell, CornerRadius::same(3), Stroke::new(1.0, t.accent), StrokeKind::Inside);
            }
        }
    }
    if resp.clicked() {
        app.run("node.set", size(shown_columns, shown_rows));
        ui.close();
    }
    ui.add_space(6.0);
    if grid.is_some() {
        if widgets::button(ui, tr("Open track editor"), false, true).clicked() {
            open_track_editor(app, ui, id, opener);
            ui.close();
        }
    } else if widgets::button(ui, tr("Create grid"), false, true).clicked() {
        app.run("node.set", size(columns, rows));
        ui.close();
    }
}

fn direction(app: &mut FigApp, ui: &mut Ui, ids: &[NodeId], l: &AutoLayout) {
    row(ui, 32.0, |ui| {
        let items = [(Icon::LayoutV, tr("Vertical")), (Icon::LayoutH, tr("Horizontal")), (Icon::LayoutGrid, tr("Grid"))];
        let active = match l.mode {
            LayoutMode::Vertical => 0,
            LayoutMode::Horizontal => 1,
            LayoutMode::Grid => 2,
        };
        // The switch fills the row: its three cells share what the wrap button leaves, so the last
        // cell and the button end at the panel's margin.
        let wrap = if l.mode != LayoutMode::Grid { 24.0 + widgets::GUTTER } else { 0.0 };
        let cell = (ui.available_width() - wrap) / items.len() as f32;
        if let Some(i) = widgets::segmented(ui, &items, Some(active), cell) {
            // Wrap carries over between the flows: rows of a horizontal one, columns of a vertical one.
            let mode = ["vertical", "horizontal", "grid"].get(i).copied().unwrap_or("grid");
            app.set_props(ids, json!({"layout": mode}));
        }
        if l.mode != LayoutMode::Grid {
            let resp = icons::button(ui, Icon::LayoutWrap, 24.0, l.wrap, tr("Wrap"));
            crate::a11y::toggle(&resp, tr("Wrap"), l.wrap);
            if resp.clicked() {
                app.set_props(ids, json!({"wrap": !l.wrap}));
            }
        }
    });
}

/// One axis' sizing, min/max keys and labels (the add-min and add-max menu items, the remove
/// button, the min and max field leads).
struct Axis {
    sizing: &'static str,
    min: &'static str,
    max: &'static str,
    add_min: &'static str,
    add_max: &'static str,
    remove: &'static str,
    min_lead: &'static str,
    max_lead: &'static str,
}

const AXES: [Axis; 2] = [
    Axis {
        sizing: "sizingH",
        min: "minWidth",
        max: "maxWidth",
        add_min: tr_noop("Add min width"),
        add_max: tr_noop("Add max width"),
        remove: tr_noop("Remove min and max width"),
        min_lead: tr_noop("Min W"),
        max_lead: tr_noop("Max W"),
    },
    Axis {
        sizing: "sizingV",
        min: "minHeight",
        max: "maxHeight",
        add_min: tr_noop("Add min height"),
        add_max: tr_noop("Add max height"),
        remove: tr_noop("Remove min and max height"),
        min_lead: tr_noop("Min H"),
        max_lead: tr_noop("Max H"),
    },
];

/// A node's min (`is_min`) or max limit on one axis.
fn limit(n: &Node, horizontal: bool, is_min: bool) -> Option<f64> {
    let cl = &n.child_layout;
    match (horizontal, is_min) {
        (true, true) => cl.min_w,
        (true, false) => cl.max_w,
        (false, true) => cl.min_h,
        (false, false) => cl.max_h,
    }
}

/// `nested`: layers inside an instance, whose proportion lock is their main's (`from_main` says so).
fn dimensions(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId], has_al: bool, nested: bool, from_main: &str) {
    let ids = sel.to_vec();
    let w_of = |n: &Node| (n.width * 100.0).round() / 100.0;
    let h_of = |n: &Node| (n.height * 100.0).round() / 100.0;
    let (w, h) = (common(doc, sel, w_of), common(doc, sel, h_of));
    let col = widgets::col_width(ui.available_width());
    if !app.ui.studio_chrome {
        widgets::sublabels(ui, tr("Dimensions"), None);
    }
    row(ui, 32.0, |ui| {
        let e = crate::variable_ui::number_field_mixed(app, ui, &ids, "width", Id::unique("lay_w"), Lead::Text("W"), w, "", col);
        app.field_of(&ids, "width", e, |_, n| w_of(n), |v| json!(v.max(0.0)));
        let e = crate::variable_ui::number_field_mixed(app, ui, &ids, "height", Id::unique("lay_h"), Lead::Text("H"), h, "", col);
        app.field_of(&ids, "height", e, |_, n| h_of(n), |v| json!(v.max(0.0)));
        let locked = common(doc, sel, |n| n.constrain_proportions).unwrap_or(false);
        let link = ui
            .add_enabled_ui(!nested, |ui| {
                icons::button(ui, if locked { Icon::LinkOn } else { Icon::LinkOff }, 24.0, locked, tr("Constrain proportions"))
            })
            .inner
            .on_disabled_hover_text(from_main);
        if link.clicked() {
            app.set_props(&ids, json!({"constrainProportions": !locked}));
        }
    });
    let parent_al = sel.iter().all(|i| parent_of(doc, *i).is_some_and(|p| p.layout.is_some()));
    let is_text = sel.iter().all(|i| matches!(doc.node(*i).map(|n| &n.kind), Some(NodeKind::Text(_))));
    if !(has_al || parent_al || is_text) {
        return;
    }
    // Min/max apply to auto layout frames and their children; absolute children neither fill nor limit.
    let can_fill = parent_al && crate::selection_cache::every(doc, sel, |n| !n.child_layout.absolute);
    let can_limit = has_al || can_fill;
    let first = sel.first().and_then(|i| doc.node(*i));
    row(ui, 32.0, |ui| {
        for (ax, axis) in AXES.iter().enumerate() {
            let horizontal = ax == 0;
            let cur = common(doc, sel, |n| if horizontal { n.child_layout.sizing_h } else { n.child_layout.sizing_v });
            let any_limit =
                sel.iter().filter_map(|i| doc.node(*i)).any(|n| limit(n, horizontal, true).is_some() || limit(n, horizontal, false).is_some());
            let label = cur.map(sizing_name).unwrap_or(tr("Mixed"));
            let icon = match cur {
                Some(Sizing::Hug) => Icon::Hug,
                Some(Sizing::Fill) => Icon::FillContainer,
                _ => Icon::Fixed,
            };
            let resp = widgets::dropdown(ui, label, col, Some(icon));
            if any_limit {
                // Limits set: tick marks on the sizing icon's ends.
                let c = pos2(resp.rect.min.x + 14.0, resp.rect.center().y);
                let tint = Tokens::get(ui.ctx()).icon_secondary;
                for dx in [-8.5, 8.5] {
                    ui.painter().line_segment([c + vec2(dx, -4.0), c + vec2(dx, 4.0)], Stroke::new(1.0, tint));
                }
            }
            let current = first.map(|n| if horizontal { n.width } else { n.height }).unwrap_or(0.0);
            let ids2 = ids.clone();
            menu_popup(&resp).width(200.0).show(|ui| {
                let mut opts = vec![(tr("Fixed"), "fixed", Sizing::Fixed, Icon::Fixed)];
                if has_al || is_text {
                    opts.push((tr("Hug contents"), "hug", Sizing::Hug, Icon::Hug));
                }
                // Across a wrapping row that hugs this axis Fill is not offered, as Hug is not
                // offered on a layer that can't hug.
                let wrapped = sel.iter().any(|i| parent_of(doc, *i).is_some_and(|p| figcraft_layout::wrapping_row_hugs_across(p, horizontal)));
                if can_fill && !wrapped {
                    opts.push((tr("Fill container"), "fill", Sizing::Fill, Icon::FillContainer));
                }
                for (l, v, sizing, icon) in opts {
                    if menu_icon_item(ui, Some(icon), Some(cur == Some(sizing)), l, "") {
                        app.set_props(&ids2, json!({axis.sizing: v}));
                        ui.close();
                    }
                }
                if can_limit {
                    ui.separator();
                    let (min, max) = (first.and_then(|n| limit(n, horizontal, true)), first.and_then(|n| limit(n, horizontal, false)));
                    let (min_icon, max_icon) = if horizontal { (Icon::AlignLeft, Icon::AlignRight) } else { (Icon::AlignTop, Icon::AlignBottom) };
                    if min.is_none() && menu_icon_item(ui, Some(min_icon), None, tr(axis.add_min), "") {
                        app.set_props(&ids2, json!({axis.min: current}));
                        ui.close();
                    }
                    if max.is_none() && menu_icon_item(ui, Some(max_icon), None, tr(axis.add_max), "") {
                        app.set_props(&ids2, json!({axis.max: current}));
                        ui.close();
                    }
                    if any_limit && menu_icon_item(ui, Some(Icon::Minus), None, tr("Remove min and max"), "") {
                        app.set_props(&ids2, json!({axis.min: null, axis.max: null}));
                        ui.close();
                    }
                }
            });
        }
    });
    if can_limit {
        for (ax, axis) in AXES.iter().enumerate() {
            limit_row(app, ui, doc, sel, ax == 0, axis, col);
        }
    }
}

/// The min/max fields of one axis (shown once either is set): min in the first column, max in the
/// second, an empty slot offers to add the missing one; the button removes both.
fn limit_row(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId], horizontal: bool, axis: &Axis, col: f32) {
    let nodes: Vec<&Node> = sel.iter().filter_map(|i| doc.node(*i)).collect();
    let has = |is_min: bool| nodes.iter().any(|n| limit(n, horizontal, is_min).is_some());
    if !has(true) && !has(false) {
        return;
    }
    let ids = sel.to_vec();
    let current = nodes.first().map(|n| if horizontal { n.width } else { n.height }).unwrap_or(0.0);
    row(ui, 32.0, |ui| {
        for (is_min, key) in [(true, axis.min), (false, axis.max)] {
            let (lead, add) = if is_min { (tr(axis.min_lead), tr(axis.add_min)) } else { (tr(axis.max_lead), tr(axis.add_max)) };
            if has(is_min) {
                let v = common(doc, sel, |n| limit(n, horizontal, is_min).map(|v| (v * 100.0).round() / 100.0)).flatten();
                let e = crate::variable_ui::number_field(app, ui, &ids, key, Id::unique(("lay_limit", key)), Lead::Text(lead), v, "", col);
                app.field(&ids, key, e, |v| json!(v.max(0.0)));
            } else if add_slot(ui, lead, add, col).clicked() {
                app.set_props(&ids, json!({key: current}));
            }
        }
        if icons::button(ui, Icon::Minus, 24.0, false, tr(axis.remove)).clicked() {
            app.set_props(&ids, json!({axis.min: null, axis.max: null}));
        }
    });
}

/// A quiet placeholder button the size of a field ("+ Max W") with the tooltip `tip`.
fn add_slot(ui: &mut Ui, label: &str, tip: &str, width: f32) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(width, FIELD_H), Sense::click());
    let resp = resp.tip(tip);
    let border = if resp.hovered() { t.field_hover_border } else { t.border };
    ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(1.0, border), StrokeKind::Inside);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 12.0, r.center().y), vec2(10.0, 10.0)), Icon::Plus, t.icon_secondary);
    ui.painter().text(pos2(r.min.x + 22.0, r.center().y), Align2::LEFT_CENTER, label, regular(11.0), t.text_secondary);
    resp
}

/// Draw the 3×3 main/cross alignment grid, auto-gap modes, grid column/row gaps and the
/// horizontal baseline checkbox. A click on a cell aligns there (an auto gap keeps its mode and
/// takes the cell's cross alignment); a double-click switches between an auto gap and the cell.
fn alignment(app: &mut FigApp, ui: &mut Ui, ids: &[NodeId], l: &AutoLayout) {
    let t = Tokens::get(ui.ctx());
    let grid_mode = l.mode == LayoutMode::Grid;
    block(ui, 76.0, 6.0, |ui| {
        let (grid, _) = ui.allocate_exact_size(vec2(72.0, 64.0), Sense::hover());
        ui.painter().rect_filled(grid, CornerRadius::same(5), t.field);
        let horizontal = l.mode != LayoutMode::Vertical;
        let cur_main = match l.main_align {
            MainAlign::Min => 0,
            MainAlign::Center => 1,
            MainAlign::Max => 2,
            MainAlign::SpaceBetween | MainAlign::SpaceAround | MainAlign::SpaceEvenly => 9,
        };
        // Wrapped lines spread across the flow light the whole cross axis, like an auto gap does
        // the main one.
        let spread = !grid_mode && l.wrap && l.content_align == ContentAlign::SpaceBetween;
        let cur_cross = match l.cross_align {
            _ if spread => 9,
            CrossAlign::Min | CrossAlign::Baseline => 0,
            CrossAlign::Center => 1,
            CrossAlign::Max => 2,
        };
        for yi in 0..3 {
            for xi in 0..3 {
                let c = pos2(grid.min.x + 12.0 + xi as f32 * 24.0, grid.min.y + 10.0 + yi as f32 * 22.0);
                let r = Rect::from_center_size(c, vec2(22.0, 20.0));
                let resp = ui.interact(r, Id::unique(("al_grid", xi, yi)), Sense::click());
                let (main_i, cross_i) = if horizontal { (xi, yi) } else { (yi, xi) };
                let on = (cur_main == main_i || cur_main == 9) && (cur_cross == cross_i || cur_cross == 9);
                if on {
                    ui.painter().rect_filled(
                        Rect::from_center_size(c, vec2(if horizontal { 4.0 } else { 12.0 }, if horizontal { 12.0 } else { 4.0 })),
                        CornerRadius::same(1),
                        ACCENT,
                    );
                } else {
                    ui.painter().circle_filled(c, if resp.hovered() { 2.5 } else { 1.5 }, if resp.hovered() { ACCENT } else { t.text_tertiary });
                }
                let m = ["min", "center", "max"][main_i];
                let cr = ["min", "center", "max"][cross_i];
                // The document the last click left and when, if that click changed it: a change
                // outside a gesture is an undo step, however full the history is.
                let click_step = Id::unique("al_grid_click_step");
                let now = ui.input(|i| i.time);
                let doc_now = |app: &FigApp| app.session.ds().ok().filter(|d| d.interaction.is_none()).map(|d| d.doc.clone());
                if resp.double_clicked() && !grid_mode {
                    // A double-click switches between an auto gap and this cell: an auto gap
                    // packs the items at the cell, packed items spread out with space between.
                    // Its first click's step is taken back so the gesture is one undo step (that
                    // click keeps an auto gap an auto gap, so `l` still says which way to switch).
                    let first = ui.data_mut(|d| d.remove_temp::<(Arc<Document>, f64)>(click_step));
                    let current = doc_now(app);
                    if first.is_some_and(|(doc, at)| current.is_some_and(|c| Arc::ptr_eq(&doc, &c)) && now - at < 1.0) {
                        let _ = app.session.undo();
                    }
                    let main = if l.main_align.is_auto_gap() { json!(m) } else { json!("spaceBetween") };
                    app.set_props(ids, json!({"mainAlign": main, "crossAlign": cr}));
                } else if resp.clicked() {
                    // An auto gap keeps its mode: the cells pick the cross alignment.
                    let main = if l.main_align.is_auto_gap() && !grid_mode { json!(l.main_align) } else { json!(m) };
                    let before = doc_now(app);
                    app.set_props(ids, json!({"mainAlign": main, "crossAlign": cr}));
                    let after = doc_now(app).filter(|a| before.is_some_and(|b| !Arc::ptr_eq(&b, a)));
                    ui.data_mut(|d| {
                        d.remove_temp::<(Arc<Document>, f64)>(click_step);
                        if let Some(after) = after {
                            d.insert_temp(click_step, (after, now));
                        }
                    });
                }
            }
        }
        ui.vertical(|ui| {
            // The alignment picker on the left, the gap and its mode stacked to its right, both
            // ending where the panel's fields do (the button column at a row's end stays free).
            let w = (ui.available_width() - 32.0).max(40.0);
            if grid_mode {
                // Grid: gap between columns and between rows.
                let e = crate::variable_ui::number_field(
                    app,
                    ui,
                    ids,
                    "columnGap",
                    Id::unique("al_gap"),
                    Lead::Icon(Icon::Gap, tr("Column gap")),
                    Some(l.gap),
                    "",
                    w,
                );
                app.field(ids, "columnGap", e, |v| json!(v.max(0.0)));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let e = crate::variable_ui::number_field(
                        app,
                        ui,
                        ids,
                        "rowGap",
                        Id::unique("al_rowgap"),
                        Lead::Icon(Icon::DistributeV, tr("Row gap")),
                        Some(l.cross_gap),
                        "",
                        w,
                    );
                    app.field(ids, "rowGap", e, |v| json!(v.max(0.0)));
                    settings_toggle(app, ui);
                });
                return;
            }
            let auto = l.main_align.is_auto_gap();
            let gap_icon = if l.mode == LayoutMode::Vertical { Icon::DistributeV } else { Icon::Gap };
            let (shown, lead) = ((!auto).then_some(l.gap), Lead::Icon(gap_icon, tr("Gap between items")));
            // The gap, with the rest of the layout's settings (strokes in layout, canvas stacking,
            // text baselines) opening from the button in the column after it.
            ui.horizontal(|ui| {
                let e = crate::variable_ui::number_field_or(app, ui, ids, "gap", Id::unique("al_gap"), shown, w, tr("Auto"), lead, "");
                app.field(ids, "gap", e, |v| json!(v));
                settings_toggle(app, ui);
            });
            ui.add_space(8.0);
            let label = match l.main_align {
                MainAlign::SpaceBetween => tr("Space between"),
                MainAlign::SpaceAround => tr("Space around"),
                MainAlign::SpaceEvenly => tr("Space evenly"),
                _ => tr("Fixed gap"),
            };
            let resp = widgets::dropdown(ui, label, w, None);
            crate::a11y::combo(&resp, tr("Auto gap"), label, crate::a11y::menu_open(&resp));
            menu_popup(&resp).show(|ui| {
                let modes = [
                    (tr("Fixed"), "min", Icon::Fixed, !auto),
                    (tr("Auto (space between)"), "spaceBetween", gap_icon, l.main_align == MainAlign::SpaceBetween),
                    (tr("Auto (space evenly)"), "spaceEvenly", Icon::AlignHCenter, l.main_align == MainAlign::SpaceEvenly),
                    (tr("Auto (space around)"), "spaceAround", Icon::Hug, l.main_align == MainAlign::SpaceAround),
                ];
                for (l, v, icon, selected) in modes {
                    if menu_icon_item(ui, Some(icon), Some(selected), l, "") {
                        app.set_props(ids, json!({"mainAlign": v}));
                        ui.close();
                    }
                }
            });
        });
    });
}

/// The open settings popover and what it edits: the document and the selection it was opened for.
/// Another selection or file in front closes it, so its rows never edit layers it was not opened on.
pub struct Settings {
    pub pop: crate::popover::Popover,
    doc: u64,
    ids: Vec<NodeId>,
}

/// The layout settings' dots button: toggles the popover. It stays enabled inside an instance —
/// the text baselines are the instance's own to set (the strokes and stacking rows inside the
/// popover are the ones that go disabled).
fn settings_toggle(app: &mut FigApp, ui: &mut Ui) {
    let open = app.ui.layout_settings.is_some();
    let more = icons::button(ui, Icon::Dots, 24.0, open, tr("Advanced"));
    crate::a11y::toggle(&more, tr("Advanced"), open);
    // The button's rect is live every frame: the outside-press hold follows the button when the
    // panel scrolls, so a click on it at its new place toggles the popover shut. The opening
    // anchor is taken once, on the press, so the popover keeps its place as the panel scrolls.
    app.ui.layout_settings_button = Some(more.rect);
    if more.clicked() {
        app.ui.layout_settings = match app.ui.layout_settings.take() {
            Some(_) => None,
            None => {
                app.ui.layout_settings_anchor = Some(more.rect.min.y);
                crate::colorpicker::close(app);
                let pop = crate::popover::Popover::new("layout_settings", tr("Auto layout")).pad(12.0);
                app.session.ds().ok().map(|d| d.uid).map(|doc| Settings { pop, doc, ids: app.session.selection() })
            }
        };
    }
}

/// Escape with the settings popover open closes it (the selection stays); false when it was not
/// open, so the key goes on to the binding that deselects.
pub fn close_settings(app: &mut FigApp) -> bool {
    app.ui.layout_settings.take().is_some()
}

/// Commit a padding field's edit: a value typed after a Cmd/Ctrl-click goes to all four sides
/// (Guide to auto layout); otherwise to the field's own side or axis.
fn padding_field(app: &mut FigApp, ui: &Ui, ids: &[NodeId], key: &str, id: Id, e: Option<FieldEdit>) {
    match e {
        Some(FieldEdit::Set(v)) if widgets::edit_began_with_command(ui, id) => app.set_props(ids, json!({"padding": v.max(0.0)})),
        e => app.field(ids, key, e, |v| json!(v.max(0.0))),
    }
}

/// The Spacing row: the H/V padding pair, or, with Individual padding on, two rows of one field
/// per side (like Individual corners).
fn spacing(app: &mut FigApp, ui: &mut Ui, ids: &[NodeId], l: &AutoLayout) {
    let col = widgets::col_width(ui.available_width());
    let [pt, pr, pb, pl] = l.padding;
    let open = ui.data(|d| d.get_temp::<bool>(Id::unique("indep_padding"))).unwrap_or(false);
    let toggle = |ui: &mut Ui| {
        if icons::button(ui, Icon::IndependentPadding, 24.0, open, tr("Individual padding")).clicked() {
            ui.data_mut(|d| d.insert_temp(Id::unique("indep_padding"), !open));
        }
    };
    if open {
        // `l` is the selection's common layout, so its sides are common too. `k` indexes
        // [top, right, bottom, left].
        let sides = [
            ("paddingLeft", tr("Left padding"), Icon::PaddingLeft, pl, 3),
            ("paddingTop", tr("Top padding"), Icon::PaddingTop, pt, 0),
            ("paddingRight", tr("Right padding"), Icon::PaddingRight, pr, 1),
            ("paddingBottom", tr("Bottom padding"), Icon::PaddingBottom, pb, 2),
        ];
        for (r, pair) in sides.chunks(2).enumerate() {
            row(ui, 32.0, |ui| {
                for (key, name, icon, v, k) in pair {
                    let id = Id::unique(("padding", *k));
                    let e = crate::variable_ui::number_field(app, ui, ids, key, id, Lead::Icon(*icon, name), Some(*v), "", col);
                    padding_field(app, ui, ids, key, id, e);
                }
                if r == 0 {
                    toggle(ui);
                }
            });
        }
    } else {
        row(ui, 32.0, |ui| {
            let e = crate::variable_ui::number_field(
                app,
                ui,
                ids,
                "paddingHorizontal",
                Id::unique("al_padh"),
                Lead::Icon(Icon::PaddingH, tr("Horizontal padding")),
                (pl == pr).then_some(pl),
                "",
                col,
            );
            padding_field(app, ui, ids, "paddingHorizontal", Id::unique("al_padh"), e);
            let e = crate::variable_ui::number_field(
                app,
                ui,
                ids,
                "paddingVertical",
                Id::unique("al_padv"),
                Lead::Icon(Icon::PaddingV, tr("Vertical padding")),
                (pt == pb).then_some(pt),
                "",
                col,
            );
            padding_field(app, ui, ids, "paddingVertical", Id::unique("al_padv"), e);
            toggle(ui);
        });
    }
    if l.mode != LayoutMode::Grid && l.wrap {
        // Wrapped rows (horizontal) or columns (vertical): the gap between them.
        let vertical = l.mode == LayoutMode::Vertical;
        let name = if vertical { tr("Column gap") } else { tr("Row gap") };
        widgets::sublabels(ui, name, None);
        row(ui, 32.0, |ui| {
            let (icon, tip) = if vertical { (Icon::Gap, tr("Gap between columns")) } else { (Icon::DistributeV, tr("Gap between rows")) };
            let spread = l.content_align == ContentAlign::SpaceBetween;
            let shown = (!spread).then_some(l.cross_gap);
            let e = crate::variable_ui::number_field_or(
                app,
                ui,
                ids,
                "crossGap",
                Id::unique("al_crossgap"),
                shown,
                col,
                tr("Auto"),
                Lead::Icon(icon, tip),
                "",
            );
            // A typed gap is a fixed gap.
            app.field_run(e, "node.set", |v| json!({"ids": ids, "props": {"crossGap": v.max(0.0), "contentAlign": "auto"}}));
            let label = if spread { tr("Space between") } else { tr("Fixed gap") };
            let resp = widgets::dropdown(ui, label, col, None);
            crate::a11y::combo(&resp, name, label, crate::a11y::menu_open(&resp));
            menu_popup(&resp).show(|ui| {
                for (l, v, icon, selected) in
                    [(tr("Fixed"), "auto", Icon::Fixed, !spread), (tr("Auto (space between)"), "spaceBetween", icon, spread)]
                {
                    if menu_icon_item(ui, Some(icon), Some(selected), l, "") {
                        app.set_props(ids, json!({"contentAlign": v}));
                        ui.close();
                    }
                }
            });
        });
    }
    if l.mode == LayoutMode::Grid && ids.len() != 1 {
        grid_counts(app, ui, ids, l);
    }
}

fn grid_counts(app: &mut FigApp, ui: &mut Ui, ids: &[NodeId], l: &AutoLayout) {
    let col = widgets::col_width(ui.available_width());
    widgets::sublabels(ui, tr("Columns"), Some(tr("Rows")));
    row(ui, 32.0, |ui| {
        let e = widgets::number_field(ui, Id::unique("al_cols"), Lead::None, Some(f64::from(l.grid_columns)), "", col, 1.0);
        app.field(ids, "gridColumns", e, |v| json!(v.max(1.0)));
        let e = widgets::number_field(ui, Id::unique("al_rows"), Lead::None, Some(f64::from(l.grid_rows)), "", col, 1.0);
        app.field(ids, "gridRows", e, |v| json!(v.max(1.0)));
    });
}

/// The advanced layout settings, in one popover: whether the frame's inside stroke takes up
/// space, which child paints on top where children overlap (canvas stacking; the layer order
/// stays), and text baselines on horizontal stacks — in that order. Inside an instance the first
/// two come from the main component, so they read disabled; the baselines stay the instance's own.
fn settings(app: &mut FigApp, ui: &mut Ui, ids: &[NodeId], l: &AutoLayout, in_instance: bool) {
    // (key, row name, current value, menu options)
    let menus = [
        (
            "strokesIncluded",
            tr("Strokes"),
            l.strokes_included,
            [(true, tr("Included in layout"), tr("Included"), Icon::StrokeIcon), (false, tr("Excluded from layout"), tr("Excluded"), Icon::Exclude)],
        ),
        (
            "reverseZ",
            tr("Canvas stacking"),
            l.reverse_z,
            [(false, tr("Last on top"), tr("Last on top"), Icon::Chevron), (true, tr("First on top"), tr("First on top"), Icon::ChevronUp)],
        ),
    ];
    ui.add_enabled_ui(!in_instance, |ui| {
        for (key, name, cur, options) in menus {
            let label = options.iter().find(|o| o.0 == cur).map_or("", |o| o.2);
            widgets::setting_row(ui, name, |ui| {
                let resp = widgets::dropdown(ui, label, widgets::SETTING_CONTROL, None);
                crate::a11y::combo(&resp, name, label, crate::a11y::menu_open(&resp));
                menu_popup(&resp).show(|ui| {
                    for (v, l, _, icon) in options {
                        if menu_icon_item(ui, Some(icon), Some(cur == v), l, "") {
                            app.set_props(ids, json!({key: v}));
                            ui.close();
                        }
                    }
                });
            });
        }
    })
    .response
    .on_disabled_hover_text(tr("In an instance, this comes from the main component"));
    // Text baselines only mean something on a horizontal stack.
    if l.mode == LayoutMode::Horizontal {
        let on = l.cross_align == CrossAlign::Baseline;
        ui.horizontal(|ui| {
            if widgets::checkbox(ui, on, tr("Align text baselines")) {
                app.set_props(ids, json!({"crossAlign": if on { "min" } else { "baseline" }}));
            }
        });
    }
}

/// The settings popover, drawn once a frame while it is open. It closes on its X, Escape and a
/// press outside (the gap row's button held out, so that button toggles it), with the selection's
/// auto layout, and when the selection or the file in front is no longer the one it opened for.
pub fn show(app: &mut FigApp, ctx: &egui::Context) {
    let Some(mut s) = app.ui.layout_settings.take() else { return };
    let Ok((uid, doc)) = app.session.ds().map(|d| (d.uid, d.doc.clone())) else { return };
    let ids = app.session.selection();
    if uid != s.doc || ids != s.ids {
        return;
    }
    let Some(Some(l)) = common(&doc, &ids, |n| n.layout.clone()) else { return };
    // The same test the section uses: an instance (or a layer in one) has its layout from the
    // main component — the popover stays, with its strokes and stacking rows disabled.
    let in_instance = crate::right::in_instance(ctx, &doc, &ids).any;
    let screen = ctx.content_rect();
    let top = app.ui.layout_settings_anchor.unwrap_or(screen.min.y + 160.0);
    let open = crate::colorpicker::beside_design_panel(app, screen, top);
    let holds: Vec<Rect> = app.ui.layout_settings_button.into_iter().collect();
    let hold = crate::popover::Hold { rects: &holds, escape: false };
    if !s.pop.show(ctx, open, hold, |ui| settings(app, ui, &ids, &l, in_instance)) {
        app.ui.layout_settings = Some(s);
    }
}

pub(crate) fn close_grid_tracks(app: &mut FigApp, ctx: &egui::Context) -> bool {
    if app.ui.grid_tracks.take().is_none() {
        return false;
    }
    let opener = ctx.data_mut(|data| {
        let id = Id::unique(GRID_TRACKS_OPENER);
        let opener = data.get_temp::<Id>(id);
        data.remove::<Id>(id);
        opener
    });
    if let Some(opener) = opener {
        ctx.memory_mut(|memory| memory.request_focus(opener));
    }
    true
}

/// Replace the usual inspector sections with the selected frame's grid editor. A changed
/// selection or document returns to the Design inspector.
pub(super) fn grid_tracks_panel(app: &mut FigApp, ui: &mut Ui) -> bool {
    let Some((uid, id)) = app.ui.grid_tracks else { return false };
    let Ok(ds) = app.session.ds() else { return false };
    if ds.uid != uid || ds.selection.as_slice() != [id] {
        return false;
    }
    let doc = ds.doc.clone();
    let Some(l) = doc.node(id).and_then(|n| n.layout.as_ref()).filter(|l| l.mode == LayoutMode::Grid) else { return false };
    let Some(g) = figcraft_layout::grid_geometry(&doc, id) else { return false };
    let title = tr("Grid tracks");
    let close_id = ui.scope_id().with(("hdr", title, 0usize));
    if let Some(opener) = ui.ctx().data(|data| data.get_temp::<Id>(Id::unique(GRID_TRACKS_OPENER)))
        && ui.ctx().memory(|memory| memory.has_focus(opener))
    {
        ui.ctx().memory_mut(|memory| memory.request_focus(close_id));
    }
    let (close, heading) = widgets::section_header_resp(ui, title, &[(Icon::Close, tr("Close grid tracks"))], false);
    crate::a11y::label(&heading, title);
    if close.is_some() {
        close_grid_tracks(app, ui.ctx());
        return false;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::separator(ui);
    let editable = !crate::right::in_instance(ui.ctx(), &doc, &[id]).any;
    ui.add_enabled_ui(editable, |ui| grid_counts(app, ui, &[id], l))
        .response
        .on_disabled_hover_text(tr("In an instance, this comes from the main component"));
    widgets::separator(ui);
    let column_rows = g.columns.len() + 1;
    let total_rows = column_rows + g.rows.len() + 1;
    let col = (widgets::col_width(ui.available_width()) - 27.0).max(40.0);
    egui::ScrollArea::vertical().id_salt(("grid_tracks", uid, id)).auto_shrink([false, false]).show_rows(ui, 32.0, total_rows, |ui, rows| {
        let mut columns = crate::list_drag::ListDrag::in_order(ui, ("grid_columns", uid, id));
        let mut row_tracks = crate::list_drag::ListDrag::in_order(ui, ("grid_rows", uid, id));
        for index in rows {
            if index == 0 || index == column_rows {
                row(ui, 32.0, |ui| {
                    let (axis, label, add, count) = if index == 0 {
                        ("columns", tr("Column sizes"), tr("Add column"), g.columns.len())
                    } else {
                        ("rows", tr("Row sizes"), tr("Add row"), g.rows.len())
                    };
                    widgets::label(ui, label, Tokens::get(ui.ctx()).text);
                    widgets::tight_end_n(ui, 1, |ui| {
                        ui.add_enabled_ui(editable && count < figcraft_layout::MAX_TRACKS, |ui| {
                            if icons::button(ui, Icon::Plus, 24.0, false, add).clicked() {
                                app.run("layout.addTrack", json!({"ids": [id], "axis": axis}));
                            }
                        });
                    });
                });
                continue;
            }
            let (axis, i, specs, ranges) = if index < column_rows {
                ("columns", index - 1, &l.column_tracks, &g.columns)
            } else {
                ("rows", index - column_rows - 1, &l.row_tracks, &g.rows)
            };
            ui.add_enabled_ui(editable, |ui| {
                let (a, b) = ranges[i];
                let track = specs.get(i).copied().unwrap_or_default();
                let size = ((b - a) * 100.0).round() / 100.0;
                let with = |sizing: &str, value: Option<f64>| {
                    let mut params = json!({"ids": [id], "axis": axis, "index": i, "sizing": sizing});
                    if let Some(v) = value {
                        params["value"] = json!(v);
                    }
                    params
                };
                let selection = Track { doc: uid, frame: id, columns: axis == "columns", index: i };
                let mut handle = None;
                let bounds = crate::right::row_rect(ui, 32.0, |ui| {
                    let active = grid_tracks::selected(ui.ctx()) == Some(selection);
                    let label = (i + 1).to_string();
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, widgets::FIELD_H), Sense::hover());
                    let grip = grid_tracks::grip(ui, rect, selection, editable && ranges.len() > 1, Tokens::get(ui.ctx()).icon_secondary);
                    grid_tracks::move_menu(app, &grip, selection, ranges.len());
                    handle = Some(grip);
                    let select = widgets::button(ui, &label, active, true);
                    crate::a11y::toggle(&select, &selection.select_label(), active);
                    if select.clicked() {
                        grid_tracks::select(ui.ctx(), selection);
                    }
                    let fill = track.sizing == Sizing::Fill;
                    let (value, suffix, step) = if fill { (track.value, "fr", 0.1) } else { (size, "", 1.0) };
                    let e = widgets::number_field(ui, Id::unique((uid, id, "al_track", axis, i)), Lead::None, Some(value), suffix, col, step);
                    app.field_run(e, "layout.setTrack", |v| with(if fill { "fill" } else { "fixed" }, Some(v.max(0.0))));
                    let (label, icon) = grid_tracks::sizing_label(track.sizing);
                    let resp = widgets::dropdown(ui, label, col, Some(icon));
                    let resp = if fill { resp.on_hover_text(tr("Fill (fr)")) } else { resp };
                    grid_tracks::sizing_menu(app, &resp, selection, track.sizing);
                    let remove = if axis == "columns" {
                        trf("Remove column {number}", &[("number", &(i + 1))])
                    } else {
                        trf("Remove row {number}", &[("number", &(i + 1))])
                    };
                    ui.add_enabled_ui(ranges.len() > 1, |ui| {
                        if icons::button(ui, Icon::Minus, 24.0, false, &remove).clicked() {
                            app.run("layout.removeTrack", json!({"ids": [id], "axis": axis, "index": i}));
                            grid_tracks::clear(ui.ctx());
                        }
                    });
                });
                if let Some(grip) = handle {
                    let reorder = if selection.columns { &mut columns } else { &mut row_tracks };
                    if grip.drag_started() {
                        grid_tracks::select(ui.ctx(), selection);
                    }
                    reorder.row_by(&grip, i, bounds, || selection.move_label());
                }
            });
        }
        for (is_columns, list) in [(true, columns), (false, row_tracks)] {
            if let Some((from, to)) = list.finish_visible(ui) {
                grid_tracks::move_to(app, ui.ctx(), Track { doc: uid, frame: id, columns: is_columns, index: from }, to);
            }
        }
        crate::a11y::scroll_focus(&mut app.ui.nav, ui);
    });
    true
}

/// A grid child's cell (single selection: column and row, 1-based; auto placement resets them)
/// and its spans.
fn grid_cell(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId]) {
    let ids = sel.to_vec();
    let col = widgets::col_width(ui.available_width());
    if let [id] = sel
        && let Some(cell) =
            parent_of(doc, *id).and_then(|p| figcraft_layout::grid_geometry(doc, p.id)).and_then(|g| g.cells.into_iter().find(|c| c.id == *id))
    {
        let anchored = doc.node(*id).is_some_and(|n| n.child_layout.grid_column.is_some() || n.child_layout.grid_row.is_some());
        widgets::sublabels(ui, tr("Column"), Some(tr("Row")));
        row(ui, 32.0, |ui| {
            // Moving on one axis pins the other where it is, so the child doesn't jump.
            let at = |c: f64, r: f64| json!({"ids": [id], "props": {"gridColumn": (c - 1.0).max(0.0), "gridRow": (r - 1.0).max(0.0)}});
            let (c0, r0) = ((cell.column + 1) as f64, (cell.row + 1) as f64);
            let e = widgets::number_field(ui, Id::unique("al_cell_col"), Lead::None, Some(c0), "", col, 1.0);
            app.field_run(e, "node.set", |v| at(v, r0));
            let e = widgets::number_field(ui, Id::unique("al_cell_row"), Lead::None, Some(r0), "", col, 1.0);
            app.field_run(e, "node.set", |v| at(c0, v));
            if anchored && icons::button(ui, Icon::Reset, 24.0, false, tr("Place automatically")).clicked() {
                app.set_props(&ids, json!({"gridColumn": null, "gridRow": null}));
            }
        });
    }
    let cs = common(doc, sel, |n| f64::from(n.child_layout.column_span()));
    let rs = common(doc, sel, |n| f64::from(n.child_layout.row_span()));
    widgets::sublabels(ui, tr("Column span"), Some(tr("Row span")));
    row(ui, 32.0, |ui| {
        let e = widgets::number_field(ui, Id::unique("al_span_c"), Lead::None, cs, "", col, 1.0);
        app.field(&ids, "gridColumnSpan", e, |v| json!(v.max(1.0)));
        let e = widgets::number_field(ui, Id::unique("al_span_r"), Lead::None, rs, "", col, 1.0);
        app.field(&ids, "gridRowSpan", e, |v| json!(v.max(1.0)));
    });
    // Alignment in the cell; Auto follows the frame's alignment.
    widgets::sublabels(ui, tr("Horizontal align"), Some(tr("Vertical align")));
    row(ui, 32.0, |ui| {
        let axes = [
            (
                "gridAlignH",
                tr("Horizontal align"),
                common(doc, sel, |n| n.child_layout.grid_align_h),
                [(tr("Left"), Icon::AlignLeft), (tr("Center"), Icon::AlignHCenter), (tr("Right"), Icon::AlignRight)],
            ),
            (
                "gridAlignV",
                tr("Vertical align"),
                common(doc, sel, |n| n.child_layout.grid_align_v),
                [(tr("Top"), Icon::AlignTop), (tr("Center"), Icon::AlignVCenter), (tr("Bottom"), Icon::AlignBottom)],
            ),
        ];
        for (key, name, cur, [min, center, max]) in axes {
            let options =
                [(None, (tr("Auto"), Icon::AutoLayout)), (Some(CellAlign::Min), min), (Some(CellAlign::Center), center), (Some(CellAlign::Max), max)];
            let label = cur.map_or(tr("Mixed"), |c| options.iter().find(|(v, _)| *v == c).map_or("", |(_, (l, _))| *l));
            let resp = widgets::dropdown(ui, label, col, None);
            crate::a11y::combo(&resp, name, label, crate::a11y::menu_open(&resp));
            menu_popup(&resp).show(|ui| {
                for (v, (l, icon)) in options {
                    if menu_icon_item(ui, Some(icon), Some(cur == Some(v)), l, "") {
                        app.set_props(&ids, json!({key: v}));
                        ui.close();
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use egui::{Event, Key, Modifiers, Pos2};
    use figcraft_engine::Session;

    use super::*;
    use crate::layers_drag_tests::Ui;

    fn control(u: &mut Ui, name: &str) -> Option<Pos2> {
        let nodes = u.frame_output(vec![]).platform_output.accesskit_update?.nodes;
        let bounds = nodes.into_iter().map(|(_, node)| node).find(|node| node.label() == Some(name))?.bounds()?;
        Some(Pos2::new(((bounds.x0 + bounds.x1) / 2.0) as f32, ((bounds.y0 + bounds.y1) / 2.0) as f32))
    }

    fn click(u: &mut Ui, at: Pos2) {
        u.button(at, true);
        u.button(at, false);
        u.frame(vec![]);
    }

    fn hover(u: &mut Ui, at: Pos2) {
        u.frame(vec![Event::PointerMoved(at)]);
        // A newly expanded Area is measured before its visible pass, as in the native event loop.
        u.frame(vec![]);
        u.frame(vec![]);
    }

    #[test]
    fn the_sidebar_grid_picker_creates_a_grid_and_the_canvas_changes_track_sizing() {
        let mut session = Session::new();
        let frame = session.execute("frame.create", &json!({"x": 220, "y": 130, "width": 360, "height": 300})).unwrap();
        let id = NodeId(frame["id"].as_u64().unwrap());
        session.execute("select.set", &json!({"ids": [id]})).unwrap();
        let mut u = Ui::new(session);
        u.ctx.enable_accesskit();
        let create = control(&mut u, "Create grid").expect("create a grid directly in the inspector");
        click(&mut u, create);
        let matrix = control(&mut u, "Choose grid dimensions").expect("grid size picker");
        click(&mut u, matrix);
        let node = u.app.session.doc().unwrap().node(id).unwrap();
        let layout = node.layout.as_ref().unwrap();
        assert_eq!(layout.mode, LayoutMode::Grid);
        assert!(layout.grid_columns > 1 && layout.grid_rows > 1);

        let before = u.app.session.undo_depth().0;
        let open = control(&mut u, "Edit grid tracks").expect("open the grid inspector");
        click(&mut u, open);
        let select = control(&mut u, "Select row 2").expect("the row is selectable");
        click(&mut u, select);
        let sizing = control(&mut u, "Row 2 sizing").expect("show the sizing control next to the canvas row");
        click(&mut u, sizing);
        let fixed = control(&mut u, "Fixed").expect("the canvas sizing menu has Fixed");
        click(&mut u, fixed);
        let node = u.app.session.doc().unwrap().node(id).unwrap();
        assert_eq!(node.layout.as_ref().unwrap().row_tracks[1].sizing, Sizing::Fixed);
        assert_eq!(u.app.session.undo_depth().0, before + 1);
    }

    #[test]
    fn hovering_grid_numbers_reveals_controls_and_keeps_the_sizing_menu_reachable() {
        for columns in [false, true] {
            let mut session = Session::new();
            let frame = session
                .execute(
                    "frame.create",
                    &json!({"x": 240, "y": 170, "width": 350, "height": 330,
                "props": {"layout": "grid", "gridColumns": 2, "rowTracks": [55, 70, 80], "columnTracks": [80, 90]}}),
                )
                .unwrap();
            let id = NodeId(frame["id"].as_u64().unwrap());
            session.execute("select.set", &json!({"ids": [id]})).unwrap();
            let mut u = Ui::new(session);
            u.ctx.enable_accesskit();
            let (number, sizing, grip) =
                if columns { ("Select column 1", "Column 1 sizing", "Move column 1") } else { ("Select row 1", "Row 1 sizing", "Move row 1") };
            let before = u.app.session.undo_depth().0;
            let at = control(&mut u, number).unwrap();
            hover(&mut u, at);
            let handle = control(&mut u, grip).expect("hover alone reveals the drag grip");
            assert!(grid_tracks::selected(&u.ctx).is_none(), "hover does not select a track");
            assert_eq!(u.app.session.undo_depth().0, before, "hover makes no document edit");
            u.frame(vec![Event::PointerMoved(handle)]);
            assert!(control(&mut u, sizing).is_some(), "crossing from the number to the grip keeps the control open");
            u.frame(vec![Event::PointerMoved(pos2(800.0, 700.0))]);
            assert!(control(&mut u, sizing).is_none(), "leaving collapses an unselected hover control");
            let at = control(&mut u, number).unwrap();
            hover(&mut u, at);
            let selector = control(&mut u, sizing).unwrap();
            click(&mut u, selector);
            let hug = control(&mut u, "Hug").expect("the hover control opens the sizing menu");
            u.frame(vec![Event::PointerMoved(hug)]);
            click(&mut u, hug);
            let layout = u.app.session.doc().unwrap().node(id).unwrap().layout.as_ref().unwrap();
            let tracks = if columns { &layout.column_tracks } else { &layout.row_tracks };
            assert_eq!(tracks[0].sizing, Sizing::Hug);
            assert_eq!(tracks[1].sizing, Sizing::Fixed);
            assert_eq!(u.app.session.undo_depth().0, before + 1, "choosing a size is one undo step");
            u.app.session.undo().unwrap();
            let layout = u.app.session.doc().unwrap().node(id).unwrap().layout.as_ref().unwrap();
            assert_eq!(if columns { layout.column_tracks[0].sizing } else { layout.row_tracks[0].sizing }, Sizing::Fixed);
        }
    }

    #[test]
    fn hovering_a_grid_number_allows_dragging_without_first_selecting_it() {
        let mut session = Session::new();
        let frame = session
            .execute(
                "frame.create",
                &json!({"x": 240, "y": 170, "width": 350, "height": 330,
            "props": {"layout": "grid", "gridColumns": 2, "columnTracks": [80, 90]}}),
            )
            .unwrap();
        let id = NodeId(frame["id"].as_u64().unwrap());
        session.execute("select.set", &json!({"ids": [id]})).unwrap();
        let mut u = Ui::new(session);
        u.ctx.enable_accesskit();
        let first = control(&mut u, "Select column 1").unwrap();
        let last = control(&mut u, "Select column 2").unwrap();
        hover(&mut u, first);
        let grip = control(&mut u, "Move column 1").expect("hover reveals the grip without a click");
        assert!(grid_tracks::selected(&u.ctx).is_none());
        let before = u.app.session.undo_depth().0;
        let to = grip + vec2(last.x - first.x + 6.0, 0.0);
        u.drag_to(grip, to);
        u.button(to, false);
        u.frame(vec![]);
        let layout = u.app.session.doc().unwrap().node(id).unwrap().layout.as_ref().unwrap();
        assert_eq!(layout.column_tracks.iter().map(|s| s.value).collect::<Vec<_>>(), [90.0, 80.0]);
        assert_eq!(u.app.session.undo_depth().0, before + 1);
    }

    #[test]
    fn grid_grips_reorder_from_the_canvas_and_inspector() {
        let mut session = Session::new();
        let frame = session
            .execute(
                "frame.create",
                &json!({"x": 240, "y": 170, "width": 350, "height": 330,
            "props": {"layout": "grid", "gridColumns": 2, "rowTracks": [55, 70, 80], "columnTracks": [80, 90]}}),
            )
            .unwrap();
        let id = NodeId(frame["id"].as_u64().unwrap());
        session.execute("select.set", &json!({"ids": [id]})).unwrap();
        let mut u = Ui::new(session);
        u.ctx.enable_accesskit();
        let drag = |u: &mut Ui, from, to| {
            u.frame(vec![Event::PointerMoved(from)]);
            u.button(from, true);
            u.frame(vec![Event::PointerMoved(to)]);
            u.button(to, false);
            u.frame(vec![]);
        };
        let tracks = |u: &Ui, columns| {
            let layout = u.app.session.doc().unwrap().node(id).unwrap().layout.as_ref().unwrap();
            let specs = if columns { &layout.column_tracks } else { &layout.row_tracks };
            specs.iter().map(|s| s.value).collect::<Vec<_>>()
        };
        let select = control(&mut u, "Select column 1").unwrap();
        let last = control(&mut u, "Select column 2").unwrap();
        click(&mut u, select);
        let grip = control(&mut u, "Move column 1").expect("canvas grip");
        let before = u.app.session.undo_depth().0;
        drag(&mut u, grip, grip + vec2(last.x - select.x + 6.0, 0.0));
        assert_eq!(tracks(&u, true), [90.0, 80.0]);
        assert_eq!(u.app.session.undo_depth().0, before + 1);
        assert_eq!(grid_tracks::selected(&u.ctx).unwrap().index, 1);

        let open = control(&mut u, "Edit grid tracks").unwrap();
        click(&mut u, open);
        let first = control(&mut u, "Move row 1").expect("inspector grip");
        let third = control(&mut u, "Move row 3").expect("inspector target");
        drag(&mut u, first, third + vec2(0.0, 9.0));
        assert_eq!(tracks(&u, false), [70.0, 80.0, 55.0]);
        assert_eq!(u.app.session.undo_depth().0, before + 2);
    }

    #[test]
    fn grid_tracks_open_in_the_inspector_and_close_without_deselecting() {
        let mut session = Session::new();
        let frame = session
            .execute("frame.create", &json!({"width": 180, "height": 220, "props": {"layout": "grid", "gridColumns": 2, "gridRows": 10}}))
            .unwrap();
        let id = NodeId(frame["id"].as_u64().unwrap());
        session.execute("select.set", &json!({"ids": [id]})).unwrap();
        let mut u = Ui::new(session);
        u.ctx.enable_accesskit();

        let opener = control(&mut u, "Edit grid tracks").expect("a grid frame offers a track editor");
        assert!(control(&mut u, "Close grid tracks").is_none());
        click(&mut u, opener);
        let close = control(&mut u, "Close grid tracks").expect("the independent inspector is visible");
        assert!(close.x > u.app.canvas.rect.max.x);
        assert!(control(&mut u, "Edit grid tracks").is_none());
        assert_eq!(u.app.session.selection(), vec![id]);

        let add = control(&mut u, "Add column").expect("add column is available in the grid inspector");
        click(&mut u, add);
        let columns = |u: &Ui| u.app.session.doc().unwrap().node(id).unwrap().layout.as_ref().unwrap().grid_columns;
        assert_eq!(columns(&u), 3);
        let remove = control(&mut u, "Remove column 2").expect("an individual column can be removed");
        click(&mut u, remove);
        assert_eq!(columns(&u), 2);
        let add = control(&mut u, "Add row").expect("add row is available in the grid inspector");
        click(&mut u, add);
        let rows = |u: &Ui| u.app.session.doc().unwrap().node(id).unwrap().layout.as_ref().unwrap().grid_rows;
        assert_eq!(rows(&u), 11);
        let remove = control(&mut u, "Remove row 2").expect("an individual row can be removed");
        click(&mut u, remove);
        assert_eq!(rows(&u), 10);

        u.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert!(control(&mut u, "Edit grid tracks").is_some());
        assert!(control(&mut u, "Close grid tracks").is_none());
        assert_eq!(u.app.session.selection(), vec![id]);
    }
}
