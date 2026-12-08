//! Prototype connections on the canvas (Prototype tab): noodles from layers to the frames they
//! act on, a "+" connection handle on selected layers that drags out a new Navigate interaction,
//! and clicking a noodle to edit its interaction.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Color32, CornerRadius, Id, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use figcraft_doc::{Document, NodeId};
use serde_json::{Value, json};

use crate::{FigApp, RightTab};

mod overlay_ghost;
mod routing;

use routing::Connection;

const HANDLE_R: f32 = 7.0;

/// A connection being dragged out of a layer's handle.
#[derive(Clone, Copy)]
struct Drag {
    source: NodeId,
    /// Where the connection leaves the layer, on the page: the view pans under a drag at the
    /// edge (#2015).
    from: figcraft_geom::Point,
    pos: Pos2,
}

/// Stable egui id for prototype connection dragging.
fn drag_id() -> Id {
    Id::unique("proto_canvas_drag")
}

fn active(app: &FigApp) -> bool {
    app.ui.right_tab == RightTab::Prototype && app.ui.present.is_none()
}

/// Screen rect of a node's axis-aligned page bounds.
fn screen_rect(app: &FigApp, doc: &Document, id: NodeId) -> Option<Rect> {
    let b = doc.world_bounds(id)?;
    Some(Rect::from_min_max(app.to_screen(b.x0, b.y0), app.to_screen(b.x1, b.y1)))
}

/// The layers on `page` with interactions, in tree order, found once per document version (the
/// tab redraws every frame; walking a large page each time would cost milliseconds).
#[derive(Clone, Default)]
struct Sources {
    doc: Option<Arc<Document>>,
    page: Option<NodeId>,
    ids: Arc<Vec<NodeId>>,
}

/// Return the cached subtree nodes with interactions for `page`, recomputing only when the
/// document pointer or page changes.
pub(crate) fn sources(ctx: &egui::Context, doc: &Arc<Document>, page: NodeId) -> Arc<Vec<NodeId>> {
    ctx.data_mut(|d| {
        let c = d.get_temp_mut_or_default::<Sources>(Id::unique("proto_canvas_sources"));
        if !(c.doc.as_ref().is_some_and(|d| Arc::ptr_eq(d, doc)) && c.page == Some(page)) {
            let ids = doc.subtree(page).into_iter().filter(|i| doc.node(*i).is_some_and(|n| !n.interactions.is_empty())).collect();
            *c = Sources { doc: Some(doc.clone()), page: Some(page), ids: Arc::new(ids) };
        }
        c.ids.clone()
    })
}

/// The prototype navigation edges (`source`, `interaction_index`, `dest`) on `page`, extracted
/// once per document version so pan, zoom, and remote-cursor repaints never re-walk every
/// interaction's action tree on every frame.
#[derive(Clone, Default)]
struct NoodleEdges {
    doc: Option<Arc<Document>>,
    page: Option<NodeId>,
    edges: Arc<Vec<(NodeId, usize, NodeId)>>,
}

pub(crate) fn noodle_edges(ctx: &egui::Context, doc: &Arc<Document>, page: NodeId) -> Arc<Vec<(NodeId, usize, NodeId)>> {
    let srcs = sources(ctx, doc, page);
    ctx.data_mut(|d| {
        let c = d.get_temp_mut_or_default::<NoodleEdges>(Id::unique("proto_canvas_noodle_edges"));
        if !(c.doc.as_ref().is_some_and(|d| Arc::ptr_eq(d, doc)) && c.page == Some(page)) {
            let mut edges = Vec::new();
            for &id in srcs.iter() {
                let Some(n) = doc.node(id) else { continue };
                for (k, it) in n.interactions.iter().enumerate() {
                    let Some(dest) = figcraft_doc::proto::walk(&it.actions).find_map(|a| a.dest()) else { continue };
                    if doc.page_of(dest) == Some(page) {
                        edges.push((id, k, dest));
                    }
                }
            }
            *c = NoodleEdges { doc: Some(doc.clone()), page: Some(page), edges: Arc::new(edges) };
        }
        c.edges.clone()
    })
}

fn visible_connections(app: &FigApp, ctx: &egui::Context, doc: &Arc<Document>, page: NodeId, selection: &[NodeId]) -> Vec<Connection> {
    let edges = noodle_edges(ctx, doc, page);
    let mut bounds = HashMap::new();
    let routes = routing::routes(edges.iter().filter_map(|&(source, index, dest)| {
        let a = (*bounds.entry(source).or_insert_with(|| screen_rect(app, doc, source)))?;
        let b = (*bounds.entry(dest).or_insert_with(|| screen_rect(app, doc, dest)))?;
        Some((source, index, a, dest, b))
    }));
    let chosen: HashSet<_> = selection.iter().copied().collect();
    routes
        .into_iter()
        .filter(|r| {
            r.has_endpoint_in(app.canvas.rect)
                && (chosen.is_empty() || chosen.contains(&r.source) || doc.ancestors(r.source).iter().any(|p| chosen.contains(p)))
        })
        .collect()
}

fn bezier(p: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    pos2(w[0] * p[0].x + w[1] * p[1].x + w[2] * p[2].x + w[3] * p[3].x, w[0] * p[0].y + w[1] * p[1].y + w[2] * p[2].y + w[3] * p[3].y)
}

/// Distance from `q` to a cubic (sampled).
fn bezier_distance(p: &[Pos2; 4], q: Pos2) -> f32 {
    let mut best = f32::INFINITY;
    let mut prev = p[0];
    for i in 1..=32 {
        let cur = bezier(p, i as f32 / 32.0);
        best = best.min(segment_distance(prev, cur, q));
        prev = cur;
    }
    best
}

fn nearest_connection(routes: &[Connection], pos: Pos2) -> Option<usize> {
    routes
        .iter()
        .enumerate()
        .filter(|(_, connection)| Rect::from_points(&connection.points).expand(5.0).contains(pos))
        .filter_map(|(i, connection)| {
            let distance = bezier_distance(&connection.points, pos);
            (distance < 5.0).then_some((i, distance))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(i, _)| i)
}

fn segment_distance(a: Pos2, b: Pos2, q: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 > 0.0 { ((q - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(q)
}

/// Handle centres of the selected layers (right edge, vertically centred).
pub(crate) fn handles(app: &FigApp, doc: &Document, sel: &[NodeId]) -> Vec<(NodeId, Pos2)> {
    sel.iter()
        .take(32)
        .filter(|i| doc.node(**i).is_some_and(|n| !n.is_page()))
        .filter_map(|i| screen_rect(app, doc, *i).map(|r| (*i, r.right_center() + vec2(HANDLE_R + 4.0, 0.0))))
        .collect()
}

/// The top-level frame under a screen point (top-most first), else the innermost section there
/// (a connection to a section opens the frame of it shown last).
fn frame_at(app: &FigApp, doc: &Document, page: NodeId, p: Pos2) -> Option<NodeId> {
    let pt = app.to_page(p);
    let under = |i: &NodeId| doc.world_bounds(*i).is_some_and(|b| b.contains(pt));
    doc.top_frames(page).into_iter().rev().find(under).or_else(|| doc.sections_in(page).into_iter().rev().find(under))
}

/// Where a dragged connection would land.
#[derive(Clone, Copy)]
enum Target {
    /// A top-level frame or section: a Navigate to it.
    Navigate(NodeId),
    /// A sibling variant of the source's own variant: a Change to it.
    ChangeTo(NodeId),
}

impl Target {
    fn node(self) -> NodeId {
        match self {
            Target::Navigate(n) | Target::ChangeTo(n) => n,
        }
    }
}

/// The variant (a child of a component set) the layer is, or sits inside.
fn variant_of(doc: &Document, source: NodeId) -> Option<NodeId> {
    let is_set = |i: NodeId| doc.node(i).is_some_and(|n| matches!(n.kind, figcraft_doc::NodeKind::ComponentSet { .. }));
    std::iter::once(source).chain(doc.ancestors(source)).find(|v| doc.node(*v).and_then(|n| n.parent).is_some_and(is_set))
}

/// What a connection dragged from `source` and released at screen point `p` targets: a sibling
/// variant of the source's own variant (Change to), else a frame other than the source's own
/// (Navigate to). `None` over the source's own variant, over the rest of its set (its background),
/// and where no frame or section is under the pointer.
fn target_at(app: &FigApp, doc: &Document, page: NodeId, source: NodeId, p: Pos2) -> Option<Target> {
    if let Some(v) = variant_of(doc, source)
        && let Some(set) = doc.node(v).and_then(|n| n.parent)
        && doc.node(set).is_some_and(|n| matches!(n.kind, figcraft_doc::NodeKind::ComponentSet { .. }))
    {
        let pt = app.to_page(p);
        let siblings = doc.node(set).map(|n| n.children.clone()).unwrap_or_default();
        if let Some(w) = siblings.into_iter().rev().find(|w| doc.world_bounds(*w).is_some_and(|b| b.contains(pt))) {
            return (w != v).then_some(Target::ChangeTo(w));
        }
        // The set's own background: nothing, as in Figma, whatever holds the set. (A set in a
        // group has no top-level frame, so the fallback below would offer a section around it.)
        if doc.world_bounds(set).is_some_and(|b| b.contains(pt)) {
            return None;
        }
    }
    frame_at(app, doc, page, p).filter(|f| doc.top_level_frame(source) != Some(*f)).map(Target::Navigate)
}

fn arrow(painter: &egui::Painter, pts: &[Pos2; 4], stroke: Stroke) {
    let tip = pts[3];
    let dir = (pts[3] - pts[2]).normalized();
    let dir = if dir.is_finite() && dir.length() > 0.5 { dir } else { vec2(1.0, 0.0) };
    let n = vec2(-dir.y, dir.x);
    let base = tip - dir * 8.0;
    painter.add(Shape::line(vec![base + n * 4.5, tip, base - n * 4.5], stroke));
}

fn plus_handle(painter: &egui::Painter, c: Pos2, hot: bool) {
    painter.circle_filled(c, HANDLE_R + if hot { 1.0 } else { 0.0 }, crate::theme::canvas_accent(painter.ctx()));
    painter.circle_stroke(c, HANDLE_R + if hot { 1.0 } else { 0.0 }, Stroke::new(1.5, Color32::WHITE));
    painter.line_segment([c - vec2(3.5, 0.0), c + vec2(3.5, 0.0)], Stroke::new(1.5, Color32::WHITE));
    painter.line_segment([c - vec2(0.0, 3.5), c + vec2(0.0, 3.5)], Stroke::new(1.5, Color32::WHITE));
}

/// Draw connections, handles and a connection being dragged.
pub fn draw(app: &FigApp, painter: &egui::Painter) {
    if !active(app) {
        return;
    }
    let Ok(ds) = app.session.ds() else { return };
    let (doc, page, sel) = (&ds.doc, ds.page, &ds.selection);
    let ctx = painter.ctx();
    let open = crate::proto_panel::editor(ctx);
    let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|p| app.canvas.rect.contains(*p));
    let dragging: Option<Drag> = ctx.data(|d| d.get_temp(drag_id()));
    overlay_ghost::draw(app, painter, doc, page);
    let accent = crate::theme::canvas_accent(ctx);
    let routes = visible_connections(app, ctx, doc, page, sel);
    let near = hover.filter(|_| dragging.is_none()).and_then(|p| nearest_connection(&routes, p));
    let mut draw_order: Vec<_> = routes
        .iter()
        .enumerate()
        .map(|(i, route)| {
            let hot = near == Some(i) || open == Some((route.source, route.index));
            let dim = sel.is_empty() && !hot;
            let color = if dim { accent.gamma_multiply(0.65) } else { accent };
            let stroke = Stroke::new(
                if hot {
                    2.5
                } else if dim {
                    1.5
                } else {
                    1.8
                },
                color,
            );
            (route, hot, stroke)
        })
        .collect();
    draw_order.sort_by_key(|(_, hot, _)| *hot);
    for &(route, hot, stroke) in &draw_order {
        if hot || sel.contains(&route.source) {
            painter.rect_stroke(route.destination, CornerRadius::ZERO, Stroke::new(1.0, accent.gamma_multiply(0.7)), StrokeKind::Outside);
        }
        if hot {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                route.points,
                false,
                Color32::TRANSPARENT,
                Stroke::new(stroke.width + 2.0, Color32::from_black_alpha(135)),
            ));
        }
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(route.points, false, Color32::TRANSPARENT, stroke));
    }
    // Keep markers above crossing lines. Draw each shared arrow once, taking its emphasis
    // from the topmost visible connection to that destination.
    for &(route, hot, _) in &draw_order {
        let radius = if hot { 4.5 } else { 3.5 };
        painter.circle(route.points[0], radius, accent, Stroke::new(1.25, Color32::WHITE));
    }
    let mut painted = HashSet::new();
    for (route, _, stroke) in draw_order.into_iter().rev() {
        if painted.insert(route.destination_id) {
            arrow(painter, &route.points, Stroke::new(stroke.width.max(1.7), stroke.color));
        }
    }
    match dragging {
        Some(d) => {
            let from = app.to_screen(d.from.x, d.from.y);
            if let Some(t) = target_at(app, doc, page, d.source, d.pos)
                && let Some(r) = screen_rect(app, doc, t.node())
            {
                painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(2.0, crate::theme::canvas_accent(painter.ctx())), StrokeKind::Outside);
            }
            let dx = ((d.pos.x - from.x).abs() * 0.5).max(30.0) * if d.pos.x >= from.x { 1.0 } else { -1.0 };
            let pts = [from, from + vec2(dx, 0.0), d.pos - vec2(dx, 0.0), d.pos];
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                pts,
                false,
                Color32::TRANSPARENT,
                Stroke::new(2.0, crate::theme::canvas_accent(painter.ctx())),
            ));
            arrow(painter, &pts, Stroke::new(2.0, accent));
            plus_handle(painter, from, true);
        }
        None => {
            if ds.text_edit.is_none() {
                for (_, c) in handles(app, doc, sel) {
                    plus_handle(painter, c, hover.is_some_and(|q| q.distance(c) <= HANDLE_R + 3.0));
                }
            }
        }
    }
}

/// Canvas input while the Prototype tab is open. Returns true when it consumed the gesture
/// (dragging from a connection handle, or clicking a noodle).
pub fn input(app: &mut FigApp, ui: &egui::Ui, resp: &egui::Response) -> bool {
    let ctx = ui.ctx().clone();
    let drag: Option<Drag> = ctx.data(|d| d.get_temp(drag_id()));
    if !active(app) {
        if drag.is_some() {
            ctx.data_mut(|d| d.remove::<Drag>(drag_id()));
        }
        overlay_ghost::end(app, &ctx);
        return false;
    }
    let (pos, pressed, down, released) = ctx.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.button_pressed(egui::PointerButton::Primary),
            i.pointer.primary_down(),
            i.pointer.button_released(egui::PointerButton::Primary),
        )
    });
    if drag.is_none() && overlay_ghost::input(app, &ctx, pos, pos.is_some_and(|p| app.canvas.rect.contains(p)) && resp.hovered()) {
        return true;
    }
    let Ok(ds) = app.session.ds() else { return false };
    let (doc, page, sel) = (ds.doc.clone(), ds.page, ds.selection.clone());
    if let Some(mut d) = drag {
        if let Some(p) = pos.or_else(|| ctx.input(|i| i.pointer.latest_pos())) {
            d.pos = p;
        }
        ctx.request_repaint();
        // Held near the edge of the canvas, or past it, the view pans toward it (#2015); the
        // connection's end stays under the pointer, and its start stays on its layer.
        if down && !released {
            super::autopan::pan(app, &ctx, d.pos);
        }
        if released || !down {
            ctx.data_mut(|m| m.remove::<Drag>(drag_id()));
            let params = target_at(app, &doc, page, d.source, d.pos).map(|t| match t {
                Target::Navigate(dest) => json!({"ids": [d.source], "dest": dest}),
                Target::ChangeTo(dest) => json!({"ids": [d.source], "action": {"type": "changeTo", "dest": dest}}),
            });
            if let Some(params) = params
                && let Some(r) = app.run("proto.interaction.add", params)
            {
                let k = r.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                crate::proto_panel::open_editor(&ctx, Some((d.source, k)));
            }
        } else {
            ctx.data_mut(|m| m.insert_temp(drag_id(), d));
        }
        return true;
    }
    let Some(pos) = pos.filter(|p| app.canvas.rect.contains(*p)) else { return false };
    if !resp.hovered() || ds.text_edit.is_some() {
        return false;
    }
    let over_handle = handles(app, &doc, &sel).into_iter().find(|(_, c)| c.distance(pos) <= HANDLE_R + 3.0);
    if over_handle.is_some() {
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if !pressed {
        return false;
    }
    if let Some((source, from)) = over_handle {
        ctx.data_mut(|m| m.insert_temp(drag_id(), Drag { source, from: app.to_page(from), pos }));
        return true;
    }
    let routes = visible_connections(app, &ctx, &doc, page, &sel);
    if let Some(n) = nearest_connection(&routes, pos).map(|i| &routes[i]) {
        app.session.set_selection(vec![n.source]);
        crate::proto_panel::open_editor(&ctx, Some((n.source, n.index)));
        return true;
    }
    if pressed && crate::proto_panel::editor(&ctx).is_some() {
        crate::proto_panel::open_editor(&ctx, None);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_frames_show_the_connections_from_their_own_layers() {
        let mut session = figcraft_engine::Session::new();
        let mut frame = |x| {
            let value = session.execute("frame.create", &json!({"x": x, "y": 0, "width": 120, "height": 160})).unwrap();
            crate::present_tests::id(&value)
        };
        let (a, b, c) = (frame(0), frame(220), frame(440));
        let source = crate::present_tests::id(
            &session.execute("shape.rectangle", &json!({"parent": a, "x": 30, "y": 50, "width": 50, "height": 40})).unwrap(),
        );
        for (from, to) in [(source, b), (b, a), (c, b)] {
            session.execute("proto.interaction.add", &json!({"ids": [from], "dest": to})).unwrap();
        }
        let mut ui = crate::present_tests::Ui::new(session);
        ui.app.ui.right_tab = RightTab::Prototype;
        ui.run("view.zoomFit", json!({}));
        ui.frames(2, Vec::new);
        let ds = ui.app.session.ds().unwrap();
        let visible = |selection| visible_connections(&ui.app, &ui.ctx, &ds.doc, ds.page, selection);
        let overview = visible(&[]);
        assert_eq!(overview.len(), 3);
        let selected = visible(&[a]);
        assert_eq!(selected.iter().map(|route| route.source).collect::<Vec<_>>(), [source]);
        let unchanged = overview.iter().find(|route| route.source == source).unwrap();
        assert_eq!(selected[0].points, unchanged.points, "selecting a frame does not shift its routes");

        let tip = unchanged.points[3];
        let rendered = ui.frame_output(Vec::new());
        let arrows = rendered
            .shapes
            .iter()
            .filter(|shape| {
                matches!(&shape.shape, Shape::Path(path)
                if path.points.len() == 3 && path.points[1].distance(tip) < 0.1)
            })
            .count();
        assert_eq!(arrows, 1, "both connections into the destination draw only one arrow");
    }

    /// A press on a connection handle takes the keyboard from the Pages list, as a press anywhere
    /// else on the canvas does, so a later Delete can't take the page (#859).
    #[test]
    fn a_press_on_a_connection_handle_ends_the_pages_list_focus() {
        let mut s = figcraft_engine::Session::new();
        let a = s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 200, "height": 150})).unwrap();
        let a = crate::present_tests::id(&a);
        s.execute("select.set", &json!({"ids": [a]})).unwrap();
        let mut u = crate::present_tests::Ui::new(s);
        u.app.ui.right_tab = RightTab::Prototype;
        u.run("view.zoomSelection", json!({}));
        u.frames(2, Vec::new);
        u.app.ui.pages_focus = u.app.session.ds().ok().map(|d| d.uid);
        let doc = u.app.session.doc().unwrap().clone();
        let (_, at) = *handles(&u.app, &doc, &[a]).first().unwrap();
        u.button(at, true);
        assert!(u.app.ui.pages_focus.is_none());
        u.button(at, false);
    }

    /// A connection dragged out of a layer and held at the canvas's edge pans the view toward it
    /// (520 px/s 2 px inside), so a frame off screen scrolls under the pointer and the link can
    /// reach it (#2015). The connection keeps leaving its layer.
    #[test]
    fn a_connection_dragged_to_the_edge_pans_until_a_frame_off_screen_is_under_it() {
        use egui::Event;
        let mut s = figcraft_engine::Session::new();
        let a = s.execute("frame.create", &json!({"x": -300, "y": -100, "width": 200, "height": 150})).unwrap();
        let a = crate::present_tests::id(&a);
        // Beyond the right edge of a 1440 x 900 screen at 100%.
        let b = s.execute("frame.create", &json!({"x": 1500, "y": -200, "width": 400, "height": 400})).unwrap();
        let b = crate::present_tests::id(&b);
        s.execute("select.set", &json!({"ids": [a]})).unwrap();
        let mut u = crate::layers_drag_tests::Ui::new(s);
        u.app.ui.right_tab = RightTab::Prototype;
        {
            let v = &mut u.app.session.ds_mut().unwrap().view;
            v.zoom = 1.0;
            v.cx = 0.0;
            v.cy = 0.0;
        }
        u.frame(vec![]);
        u.frame(vec![]);
        let rect = u.app.canvas.rect;
        let doc = u.app.session.doc().unwrap().clone();
        let (_, at) = *handles(&u.app, &doc, &[a]).first().unwrap();
        let start = u.app.to_page(at);
        u.button(at, true);
        let out = pos2(rect.max.x - 40.0, at.y);
        u.frame(vec![Event::PointerMoved(out)]);
        u.frame(vec![]);
        assert_eq!(u.app.session.ds().unwrap().view.cx, 0.0, "40 px in: no pan");
        let edge = pos2(rect.max.x - 2.0, at.y);
        u.frame(vec![Event::PointerMoved(edge)]);
        let mut frames = 1;
        let under_pointer = |u: &crate::layers_drag_tests::Ui| {
            let doc = u.app.session.doc().unwrap().clone();
            frame_at(&u.app, &doc, u.app.session.ds().unwrap().page, edge)
        };
        assert_eq!(under_pointer(&u), None, "nothing there yet");
        while under_pointer(&u) != Some(b) && frames < 600 {
            u.frame(vec![]);
            frames += 1;
        }
        let cx = u.app.session.ds().unwrap().view.cx;
        assert!((cx - 520.0 * f64::from(frames) / 60.0).abs() < 1.0, "{frames} frames panned {cx}");
        // It still leaves the layer where it started, now pushed off to the left on screen.
        let drag: Drag = u.ctx.data(|d| d.get_temp(drag_id())).expect("the drag goes on");
        assert_eq!(drag.from, start);
        assert!(u.app.to_screen(start.x, start.y).x < at.x - 600.0);
        u.button(edge, false);
        let doc = u.app.session.doc().unwrap().clone();
        let links = doc.node(a).map(|n| n.interactions.clone()).unwrap_or_default();
        assert_eq!(links.len(), 1, "the link was made");
        assert!(
            matches!(links[0].actions.as_slice(), [figcraft_doc::proto::Action::Navigate { dest, .. }] if *dest == b),
            "to the frame that scrolled in"
        );
    }

    #[test]
    fn curves_leave_the_facing_side() {
        let a = Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 20.0));
        let b = Rect::from_min_size(pos2(200.0, 100.0), vec2(100.0, 200.0));
        let routed = routing::routes([(NodeId(1), 0, a, NodeId(2), b), (NodeId(2), 0, b, NodeId(1), a)]);
        let c = routed[0].points;
        assert_eq!(c[0], pos2(50.0, 10.0));
        assert_eq!(c[3], pos2(200.0, 200.0));
        let back = routed[1].points;
        assert_eq!(back[0], pos2(200.0, 200.0));
        assert_eq!(back[3], pos2(50.0, 10.0));
        assert!(bezier_distance(&c, bezier(&c, 0.5)) < 0.5);
        assert!(bezier_distance(&c, pos2(0.0, 300.0)) > 50.0);
    }
}
