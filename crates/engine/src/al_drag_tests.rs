//! Dragging children of wrapping and grid auto layout frames.

use serde_json::json;

use crate::Session;
use crate::params::id_of;
use crate::tools::{PointerEvent, PointerKind};
use figcraft_doc::NodeId;

fn id(v: serde_json::Value) -> NodeId {
    id_of(&v["id"]).unwrap()
}

fn drag(s: &mut Session, from: (f64, f64), to: (f64, f64)) {
    s.pointer(&PointerEvent::at(PointerKind::Down, from.0, from.1, 1.0)).unwrap();
    s.pointer(&PointerEvent::at(PointerKind::Move, (from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, 1.0)).unwrap();
    s.pointer(&PointerEvent::at(PointerKind::Move, to.0, to.1, 1.0)).unwrap();
    s.pointer(&PointerEvent::at(PointerKind::Up, to.0, to.1, 1.0)).unwrap();
}

/// Tests that intentionally enter another container advance the hover clock, without sleeping.
pub(crate) fn hold_for_nesting(s: &mut Session, event: &PointerEvent) {
    if s.tool.nest_hover.target.is_some() {
        s.tool.nest_hover.since = Some(web_time::Instant::now() - std::time::Duration::from_secs(4));
        s.pointer(event).unwrap();
    }
}

fn grid_cards() -> (Session, NodeId, NodeId, NodeId, NodeId) {
    let mut s = Session::new();
    let grid = id(s.execute("frame.create", &json!({"width": 260, "height": 100})).unwrap());
    let mut cards = Vec::new();
    for x in [0, 140] {
        cards.push(id(s.execute("frame.create", &json!({"parent": grid, "x": x, "width": 120, "height": 100})).unwrap()));
    }
    let inner = id(s.execute("shape.rectangle", &json!({"parent": cards[0], "x": 35, "y": 30, "width": 50, "height": 40})).unwrap());
    s.execute("layout.add", &json!({"ids": [grid]})).unwrap();
    s.execute("node.set", &json!({"id": grid, "props": {"layoutMode": "grid", "gridColumns": 2, "gridRows": 1, "sizingH": "fixed", "sizingV": "fixed", "width": 260, "height": 100, "gap": 20, "padding": 0}})).unwrap();
    s.execute("select.set", &json!({"ids": [inner]})).unwrap();
    (s, grid, cards[0], cards[1], inner)
}

#[test]
fn a_quick_grid_drag_moves_the_whole_card_and_does_not_nest_in_its_neighbor() {
    let (mut s, grid, card, neighbor, inner) = grid_cards();
    s.execute("select.set", &json!({"ids": [card]})).unwrap();
    let from = s.doc().unwrap().world_bounds(inner).unwrap().center();
    let to = s.doc().unwrap().world_bounds(neighbor).unwrap().center();
    drag(&mut s, (from.x, from.y), (to.x, to.y));
    let doc = s.doc().unwrap();
    assert_eq!(doc.node(inner).unwrap().parent, Some(card));
    assert_eq!(doc.node(card).unwrap().parent, Some(grid));
    assert_eq!(doc.node(card).unwrap().child_layout.grid_column, Some(1));
    assert_eq!(s.selection(), vec![card]);
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().node(card).unwrap().child_layout.grid_column, None);
}

#[test]
fn sustained_hover_allows_nesting_and_leaving_the_target_resets_the_wait() {
    let (mut s, grid, card, neighbor, inner) = grid_cards();
    s.execute("select.set", &json!({"ids": [card]})).unwrap();
    let from = s.doc().unwrap().world_bounds(inner).unwrap().center();
    let to = s.doc().unwrap().world_bounds(neighbor).unwrap().center();
    let event = PointerEvent::at(PointerKind::Move, to.x, to.y, 1.0);
    s.pointer(&PointerEvent::at(PointerKind::Down, from.x, from.y, 1.0)).unwrap();
    s.pointer(&event).unwrap();
    assert_eq!(s.doc().unwrap().node(card).unwrap().parent, Some(grid));
    s.tool.nest_hover.since = Some(web_time::Instant::now() - std::time::Duration::from_secs(4));
    s.pointer(&PointerEvent::at(PointerKind::Move, 600.0, 300.0, 1.0)).unwrap();
    s.pointer(&event).unwrap();
    assert_ne!(s.tool.overlay.drop_target, Some(neighbor), "returning starts a new wait");
    s.tool.nest_hover.since = Some(web_time::Instant::now() - std::time::Duration::from_secs(4));
    // The same held pointer must be processed when the timer expires, without another movement.
    s.pointer(&event).unwrap();
    assert_eq!(s.tool.overlay.drop_target, Some(neighbor));
    s.pointer(&PointerEvent::at(PointerKind::Up, to.x, to.y, 1.0)).unwrap();
    assert_eq!(s.doc().unwrap().node(card).unwrap().parent, Some(neighbor));
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().node(card).unwrap().parent, Some(grid));
}

#[test]
fn dragging_inside_a_component_respects_the_immediate_frame_and_leaves_the_outer_grid_alone() {
    for component in [false, true] {
        for mode in ["free", "horizontal", "grid"] {
            let (mut s, grid, card, neighbor, _) = grid_cards();
            let card = if component { id(s.execute("component.create", &json!({"ids": [card]})).unwrap()) } else { card };
            let frame = id(s.execute("frame.create", &json!({"parent": card, "x": 10, "y": 10, "width": 100, "height": 80})).unwrap());
            let a = id(s.execute("shape.rectangle", &json!({"parent": frame, "x": 5, "y": 5, "width": 20, "height": 20})).unwrap());
            let b = id(s.execute("shape.rectangle", &json!({"parent": frame, "x": 65, "y": 5, "width": 20, "height": 20})).unwrap());
            if mode != "free" {
                s.execute("layout.add", &json!({"ids": [frame]})).unwrap();
                s.execute("node.set", &json!({"id": frame, "props": {"layoutMode": mode, "gridColumns": 2, "gridRows": 1, "sizingH": "fixed", "sizingV": "fixed", "width": 100, "height": 80, "gap": 10, "padding": 0}})).unwrap();
            }
            s.execute("select.set", &json!({"ids": [a]})).unwrap();
            let outer = |s: &Session| {
                let doc = s.doc().unwrap();
                let items = [card, neighbor].map(|i| {
                    let n = doc.node(i).unwrap();
                    json!([n.parent, n.transform, n.child_layout])
                });
                json!([doc.node(grid).unwrap().children, items])
            };
            let before_outer = outer(&s);
            let before = s.doc().unwrap().node(a).unwrap().transform;
            let from = s.doc().unwrap().world_bounds(a).unwrap().center();
            let to = if mode == "free" {
                figcraft_geom::Point::new(from.x + 12.0, from.y + 14.0)
            } else {
                s.doc().unwrap().world_bounds(b).unwrap().center()
            };
            drag(&mut s, (from.x, from.y), (to.x, to.y));
            assert_eq!(s.selection(), vec![a], "component={component}, mode={mode}");
            assert_eq!(s.doc().unwrap().node(a).unwrap().parent, Some(frame));
            assert_eq!(outer(&s), before_outer, "the outer grid keeps its layers, cells and positions");
            if mode == "free" {
                assert_ne!(s.doc().unwrap().node(a).unwrap().transform, before, "the selected element moved locally");
            } else {
                assert_eq!(s.doc().unwrap().node(frame).unwrap().children, vec![b, a], "only the immediate layout reorders");
            }
            s.undo().unwrap();
            assert_eq!(s.doc().unwrap().node(a).unwrap().transform, before);
            assert_eq!(s.doc().unwrap().node(frame).unwrap().children, vec![a, b]);
            assert_eq!(outer(&s), before_outer);
        }
    }
}

#[test]
fn a_group_accepts_a_drop_only_after_the_hover_wait() {
    let mut s = Session::new();
    let background = id(s.execute("shape.rectangle", &json!({"x": 300, "width": 200, "height": 200})).unwrap());
    let group = id(s.execute("object.group", &json!({"ids": [background]})).unwrap());
    let item = id(s.execute("shape.rectangle", &json!({"width": 50, "height": 40})).unwrap());
    s.pointer(&PointerEvent::at(PointerKind::Down, 25.0, 20.0, 1.0)).unwrap();
    let event = PointerEvent::at(PointerKind::Move, 400.0, 100.0, 1.0);
    s.pointer(&event).unwrap();
    assert_ne!(s.tool.overlay.drop_target, Some(group));
    s.tool.nest_hover.since = Some(web_time::Instant::now() - std::time::Duration::from_secs(4));
    s.pointer(&event).unwrap();
    assert_eq!(s.tool.overlay.drop_target, Some(group));
    s.pointer(&PointerEvent::at(PointerKind::Up, event.x, event.y, 1.0)).unwrap();
    assert_eq!(s.doc().unwrap().node(item).unwrap().parent, Some(group));
}

/// A frame with six 50×30 children in auto layout of `mode`.
fn frame_with_kids(s: &mut Session, props: serde_json::Value) -> (NodeId, Vec<NodeId>) {
    let f = id(s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 200, "height": 200})).unwrap());
    let kids: Vec<NodeId> =
        (0..6).map(|i| id(s.execute("shape.rectangle", &json!({"x": i * 60, "y": 0, "width": 50, "height": 30, "parent": f})).unwrap())).collect();
    s.execute("layout.add", &json!({"ids": [f]})).unwrap();
    s.execute("node.set", &json!({"id": f, "props": props})).unwrap();
    s.execute("select.none", &json!({})).unwrap();
    (f, kids)
}

#[test]
fn wrap_drag_reorders_by_row_and_position() {
    let mut s = Session::new();
    let (f, kids) = frame_with_kids(
        &mut s,
        json!({"layoutMode": "horizontal", "wrap": true, "width": 200, "sizingH": "fixed", "gap": 10, "crossGap": 10, "padding": 0}),
    );
    let b = |s: &Session, i: NodeId| s.doc().unwrap().world_bounds(i).unwrap();
    // Three per row: kid 4 sits in the second row.
    assert!(b(&s, kids[3]).y0 > b(&s, kids[0]).y0, "wrapped into two rows");
    // Drag the first child into the second row, just before kid 5.
    let from = b(&s, kids[0]).center();
    let k5 = b(&s, kids[5]);
    drag(&mut s, (from.x, from.y), (k5.x0 + 5.0, k5.center().y));
    let order = s.doc().unwrap().node(f).unwrap().children.clone();
    assert_eq!(order, vec![kids[1], kids[2], kids[3], kids[4], kids[0], kids[5]], "{order:?}");
    // Right of a row's last child: after it.
    let from = b(&s, kids[5]).center();
    let k1 = b(&s, kids[2]);
    drag(&mut s, (from.x, from.y), (k1.x1 + 4.0, k1.center().y));
    let order = s.doc().unwrap().node(f).unwrap().children.clone();
    assert_eq!(order.get(..3), Some(&[kids[1], kids[2], kids[5]][..]), "{order:?}");
}

#[test]
fn grid_drag_takes_the_cell_under_the_pointer() {
    let mut s = Session::new();
    let (f, kids) = frame_with_kids(&mut s, json!({"layoutMode": "grid", "gridColumns": 3, "gridRows": 2}));
    let geometry = figcraft_layout::grid_geometry(s.doc().unwrap(), f).unwrap();
    let (c2, r1) = (geometry.columns[2], geometry.rows[1]);
    let to = s.doc().unwrap().world_transform(f) * figcraft_geom::Point::new((c2.0 + c2.1) / 2.0, (r1.0 + r1.1) / 2.0);
    let from = s.doc().unwrap().world_bounds(kids[0]).unwrap().center();
    drag(&mut s, (from.x, from.y), (to.x, to.y));
    let cl = s.doc().unwrap().node(kids[0]).unwrap().child_layout.clone();
    assert_eq!((cl.grid_column, cl.grid_row), (Some(2), Some(1)));
    assert!(s.tool.overlay.drop_cell.is_none(), "the cell indicator clears on release");
    s.undo().unwrap();
    let cl = s.doc().unwrap().node(kids[0]).unwrap().child_layout.clone();
    assert_eq!((cl.grid_column, cl.grid_row), (None, None), "one undo step");
}

/// The layer tree and the occupied cells must read in the same order, without overlapping spans.
fn assert_grid_order(s: &Session, frame: NodeId) -> Vec<NodeId> {
    let doc = s.doc().unwrap();
    let mut cells = figcraft_layout::grid_geometry(doc, frame).unwrap().cells;
    for (i, a) in cells.iter().enumerate() {
        for b in &cells[i + 1..] {
            assert!(
                a.column + a.column_span <= b.column
                    || b.column + b.column_span <= a.column
                    || a.row + a.row_span <= b.row
                    || b.row + b.row_span <= a.row,
                "overlapping cells: {a:?}, {b:?}"
            );
        }
    }
    cells.sort_by_key(|c| (c.row, c.column));
    let visual: Vec<_> = cells.iter().map(|c| c.id).collect();
    let layers: Vec<_> = doc.node(frame).unwrap().children.iter().copied().filter(|id| visual.contains(id)).collect();
    assert_eq!(layers, visual, "layers follow the grid's reading order");
    visual
}

#[test]
fn repeated_grid_drags_displace_anchored_siblings_and_keep_the_layers_in_reading_order() {
    for columns in [1, 3] {
        let mut s = Session::new();
        let (frame, kids) = frame_with_kids(&mut s, json!({"layoutMode": "grid", "gridColumns": columns, "gap": 8, "crossGap": 8}));
        for (i, child) in kids.iter().enumerate() {
            s.execute("node.set", &json!({"id": child, "props": {"gridColumn": i % columns, "gridRow": i / columns}})).unwrap();
        }
        // Imported grids can have a layer order unrelated to their explicit cells.
        s.doc_mut().unwrap().get_mut(frame).unwrap().children.reverse();
        let mut expected = kids.clone();
        for (from, to) in [(0, 5), (4, 0), (2, 4), (5, 1)] {
            let item = expected[from];
            let a = s.doc().unwrap().world_bounds(item).unwrap().center();
            let b = s.doc().unwrap().world_bounds(expected[to]).unwrap().center();
            s.execute("select.set", &json!({"ids": [item]})).unwrap();
            drag(&mut s, (a.x, a.y), (b.x, b.y));
            expected.remove(from);
            expected.insert(to, item);
            assert_eq!(assert_grid_order(&s, frame), expected);
            s.undo().unwrap();
            s.redo().unwrap();
            assert_eq!(assert_grid_order(&s, frame), expected, "redo restores both orders together");
        }
        // A layer-panel drop must also move the corresponding grid item.
        let last = *expected.last().unwrap();
        s.execute("layers.reparent", &json!({"ids": [last], "parent": frame, "index": 0})).unwrap();
        expected.pop();
        expected.insert(0, last);
        assert_eq!(assert_grid_order(&s, frame), expected);
        s.execute("node.reorder", &json!({"id": last, "index": 5})).unwrap();
        expected.remove(0);
        expected.push(last);
        assert_eq!(assert_grid_order(&s, frame), expected);
    }
}

#[test]
fn dragging_a_grid_item_repairs_existing_cell_collisions_without_touching_absolute_items() {
    let mut s = Session::new();
    let (frame, kids) = frame_with_kids(&mut s, json!({"layoutMode": "grid", "gridColumns": 3}));
    for child in &kids {
        s.execute("node.set", &json!({"id": child, "props": {"gridColumn": 0, "gridRow": 0}})).unwrap();
    }
    s.execute("node.set", &json!({"id": kids[5], "props": {"absolute": true, "x": 400, "y": 400}})).unwrap();
    let absolute = s.doc().unwrap().world_bounds(kids[5]).unwrap();
    crate::canvas::grid_drag::reorder(s.doc_mut().unwrap(), frame, &[kids[0]], 2, 1).unwrap();
    assert_eq!(assert_grid_order(&s, frame).len(), 5);
    assert_eq!(s.doc().unwrap().world_bounds(kids[5]).unwrap(), absolute);
}

#[test]
fn several_grid_items_move_together_in_reading_order() {
    let mut s = Session::new();
    let (frame, kids) = frame_with_kids(&mut s, json!({"layoutMode": "grid", "gridColumns": 3}));
    s.execute("select.set", &json!({"ids": [kids[1], kids[0]]})).unwrap();
    let a = s.doc().unwrap().world_bounds(kids[0]).unwrap().center();
    let b = s.doc().unwrap().world_bounds(kids[4]).unwrap().center();
    drag(&mut s, (a.x, a.y), (b.x, b.y));
    assert_eq!(assert_grid_order(&s, frame), vec![kids[2], kids[3], kids[4], kids[5], kids[0], kids[1]]);
}

#[test]
fn grid_drag_outlines_the_settled_spanning_cell_before_release() {
    let mut s = Session::new();
    let (frame, kids) = frame_with_kids(
        &mut s,
        json!({"layoutMode": "grid", "gridColumns": 3, "gridRows": 3, "sizingH": "fixed", "width": 240, "gap": 12, "crossGap": 10}),
    );
    let child = kids[0];
    s.execute("node.set", &json!({"id": child, "props": {"gridColumnSpan": 2}})).unwrap();
    let doc = s.doc().unwrap();
    let initial = figcraft_layout::grid_geometry(doc, frame).unwrap();
    let (col, row) = (initial.columns[1], initial.rows[1]);
    let target = doc.world_transform(frame) * figcraft_geom::Point::new((col.0 + col.1) / 2.0, (row.0 + row.1) / 2.0);
    let start = doc.world_bounds(child).unwrap().center();
    s.pointer(&PointerEvent::at(PointerKind::Down, start.x, start.y, 1.0)).unwrap();
    s.pointer(&PointerEvent::at(PointerKind::Move, target.x, target.y, 1.0)).unwrap();

    let doc = s.doc().unwrap();
    let grid = figcraft_layout::grid_geometry(doc, frame).unwrap();
    let cell = grid.cells.iter().find(|cell| cell.id == child).unwrap();
    assert_eq!((cell.column, cell.row, cell.column_span), (1, 1, 2));
    let [first, second, third, _] = s.tool.overlay.drop_cell.expect("preview outlines the cell before release");
    let inverse = doc.world_transform(frame).inverse();
    let rect = grid.cell_rect(cell);
    assert!(((inverse * first).x - rect.x0).abs() < 1e-6);
    assert!(((inverse * second).x - rect.x1).abs() < 1e-6);
    assert!(((inverse * third).y - rect.y1).abs() < 1e-6);
    assert!(rect.x1 > grid.columns[cell.column].1, "the marker includes the entire span");

    s.pointer(&PointerEvent::at(PointerKind::Up, target.x, target.y, 1.0)).unwrap();
    assert!(s.tool.overlay.drop_cell.is_none());
    let final_grid = figcraft_layout::grid_geometry(s.doc().unwrap(), frame).unwrap();
    let final_cell = final_grid.cells.iter().find(|cell| cell.id == child).unwrap();
    assert_eq!(final_grid.cell_rect(final_cell), rect);
    assert_grid_order(&s, frame);
}

/// Three 60 x 60 rectangles in a row (or column), gap 20, at 0, 80 and 160 along the flow.
fn three(s: &mut Session, mode: &str) -> (NodeId, [NodeId; 3]) {
    let f = id(s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 300, "height": 300})).unwrap());
    let kids: Vec<NodeId> =
        (0..3).map(|_| id(s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 60, "height": 60, "parent": f})).unwrap())).collect();
    s.execute("layout.add", &json!({"ids": [f]})).unwrap();
    s.execute("node.set", &json!({"id": f, "props": {"layoutMode": mode, "gap": 20, "padding": 0, "sizingH": "fixed", "sizingV": "fixed", "width": 300, "height": 300}})).unwrap();
    s.execute("select.none", &json!({})).unwrap();
    (f, [kids[0], kids[1], kids[2]])
}

/// The order after dragging kid `which` by `by` along the flow, grabbed `grab` from its start edge.
fn dragged_order(mode: &str, which: usize, grab: f64, by: f64) -> Vec<usize> {
    let mut s = Session::new();
    let (f, kids) = three(&mut s, mode);
    let vertical = mode == "vertical";
    let b = s.doc().unwrap().world_bounds(kids[which]).unwrap();
    let from = if vertical { (b.center().x, b.y0 + grab) } else { (b.x0 + grab, b.center().y) };
    let to = if vertical { (from.0, from.1 + by) } else { (from.0 + by, from.1) };
    drag(&mut s, from, to);
    let order = s.doc().unwrap().node(f).unwrap().children.clone();
    order.iter().map(|c| kids.iter().position(|k| k == c).unwrap()).collect()
}

#[test]
fn a_child_dragged_right_passes_a_sibling_when_its_leading_edge_reaches_the_siblings_middle() {
    assert_eq!(dragged_order("horizontal", 0, 30.0, 49.0), vec![0, 1, 2]);
    assert_eq!(dragged_order("horizontal", 0, 30.0, 50.0), vec![1, 0, 2]);
    assert_eq!(dragged_order("horizontal", 0, 30.0, 129.0), vec![1, 0, 2]);
    assert_eq!(dragged_order("horizontal", 0, 30.0, 130.0), vec![1, 2, 0]);
}

#[test]
fn where_the_child_is_grabbed_does_not_change_its_slot() {
    assert_eq!(dragged_order("horizontal", 0, 10.0, 49.0), vec![0, 1, 2]);
    assert_eq!(dragged_order("horizontal", 0, 10.0, 50.0), vec![1, 0, 2]);
    assert_eq!(dragged_order("horizontal", 0, 10.0, 129.0), vec![1, 0, 2]);
    assert_eq!(dragged_order("horizontal", 0, 10.0, 130.0), vec![1, 2, 0]);
}

#[test]
fn a_child_dragged_left_passes_a_sibling_by_its_left_edge() {
    assert_eq!(dragged_order("horizontal", 2, 30.0, -49.0), vec![0, 1, 2]);
    assert_eq!(dragged_order("horizontal", 2, 30.0, -50.0), vec![0, 2, 1]);
    assert_eq!(dragged_order("horizontal", 2, 30.0, -130.0), vec![2, 0, 1]);
}

#[test]
fn a_column_reorders_by_the_bottom_edge() {
    assert_eq!(dragged_order("vertical", 0, 30.0, 50.0), vec![1, 0, 2]);
    assert_eq!(dragged_order("vertical", 0, 30.0, 130.0), vec![1, 2, 0]);
}

#[test]
fn a_child_dragged_left_passes_the_second_sibling_one_pixel_later() {
    assert_eq!(dragged_order("horizontal", 2, 30.0, -129.0), vec![0, 2, 1]);
}

#[test]
fn a_column_reorders_at_the_boundaries_both_ways() {
    assert_eq!(dragged_order("vertical", 0, 30.0, 49.0), vec![0, 1, 2]);
    assert_eq!(dragged_order("vertical", 0, 30.0, 129.0), vec![1, 0, 2]);
    assert_eq!(dragged_order("vertical", 2, 30.0, -49.0), vec![0, 1, 2]);
    assert_eq!(dragged_order("vertical", 2, 30.0, -50.0), vec![0, 2, 1]);
    assert_eq!(dragged_order("vertical", 2, 30.0, -129.0), vec![0, 2, 1]);
    assert_eq!(dragged_order("vertical", 2, 30.0, -130.0), vec![2, 0, 1]);
}

#[test]
fn a_drag_with_no_move_along_the_flow_keeps_the_slot() {
    // Back at the start, and a drag across the flow only, with snapping on (the default).
    assert_eq!(dragged_order("horizontal", 1, 30.0, 0.0), vec![0, 1, 2]);
    assert_eq!(dragged_order("vertical", 1, 30.0, 0.0), vec![0, 1, 2]);
    let mut s = Session::new();
    let (f, kids) = three(&mut s, "horizontal");
    let b = s.doc().unwrap().world_bounds(kids[1]).unwrap();
    let from = (b.center().x, b.center().y);
    drag(&mut s, from, (from.0, from.1 + 40.0));
    let order = s.doc().unwrap().node(f).unwrap().children.clone();
    assert_eq!(order, kids.to_vec());
}

#[test]
fn several_dragged_children_use_their_combined_box() {
    // Kids 0 and 1 together span 0..140; moved right by 49 the leading edge is at 189, just short of the middle of kid 2 (190).
    for (by, expected) in [(49.0, vec![0, 1, 2]), (50.0, vec![2, 0, 1])] {
        let mut s = Session::new();
        let (f, kids) = three(&mut s, "horizontal");
        s.execute("select.set", &json!({"ids": [kids[0], kids[1]]})).unwrap();
        let b = s.doc().unwrap().world_bounds(kids[0]).unwrap();
        let from = (b.center().x, b.center().y);
        drag(&mut s, from, (from.0 + by, from.1));
        let order: Vec<usize> = s.doc().unwrap().node(f).unwrap().children.iter().map(|c| kids.iter().position(|k| k == c).unwrap()).collect();
        assert_eq!(order, expected, "by {by}");
    }
}
