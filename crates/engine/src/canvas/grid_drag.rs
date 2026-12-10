//! Grid drags move a slot and its siblings together, rather than stacking two anchored cells.

use figcraft_doc::{Document, NodeId};

use crate::Result;

/// Place a single dragged item in its requested cell and let its siblings make room. Multiple
/// selected items move as a block in reading order. Store that same order in the layer tree.
pub(crate) fn reorder(doc: &mut Document, parent: NodeId, moving: &[NodeId], column: u32, row: u32) -> Result<()> {
    let Some(geometry) = figcraft_layout::grid_geometry(doc, parent) else { return Ok(()) };
    let mut cells = geometry.cells;
    cells.sort_by_key(|c| (c.row, c.column));
    let mut flow: Vec<_> = cells.iter().map(|c| c.id).collect();
    let selected: Vec<_> = flow.iter().copied().filter(|c| moving.contains(c)).collect();
    if selected.is_empty() {
        return Ok(());
    }
    let at = cells.iter().take_while(|c| (c.row, c.column) < (row as usize, column as usize)).count();
    flow.retain(|c| !selected.contains(c));
    for (offset, id) in selected.iter().enumerate() {
        flow.insert((at + offset).min(flow.len()), *id);
    }
    for id in &flow {
        let cl = &mut doc.get_mut(*id)?.child_layout;
        cl.grid_column = None;
        cl.grid_row = None;
    }
    if let [id] = selected.as_slice() {
        let cl = &mut doc.get_mut(*id)?.child_layout;
        cl.grid_column = Some(column);
        cl.grid_row = Some(row);
    }
    let Some(layout) = doc.node(parent).and_then(|n| n.layout.as_ref()) else { return Ok(()) };
    let (mut settled, _) = figcraft_layout::grid_place(doc, layout, &flow);
    settled.sort_by_key(|c| (c.row, c.column));
    // Explicit cells preserve empty destinations and spans. A later Layers-panel reorder clears
    // these anchors so its own order drives placement again.
    for cell in &settled {
        let cl = &mut doc.get_mut(cell.id)?.child_layout;
        cl.grid_column = Some(cell.column as u32);
        cl.grid_row = Some(cell.row as u32);
    }
    write_order(doc, parent, &settled)
}

/// Keyboard cell moves also keep the layer list in reading order.
pub(crate) fn follow_cells(doc: &mut Document, parent: NodeId) -> Result<()> {
    let Some(geometry) = figcraft_layout::grid_geometry(doc, parent) else { return Ok(()) };
    let mut cells = geometry.cells;
    cells.sort_by_key(|c| (c.row, c.column));
    write_order(doc, parent, &cells)
}

fn write_order(doc: &mut Document, parent: NodeId, cells: &[figcraft_layout::GridCell]) -> Result<()> {
    let flow: std::collections::BTreeSet<_> = cells.iter().map(|c| c.id).collect();
    let mut ordered = cells.iter().map(|c| c.id);
    for child in &mut doc.get_mut(parent)?.children {
        if flow.contains(child)
            && let Some(id) = ordered.next()
        {
            *child = id;
        }
    }
    Ok(())
}

/// Reordering the layer list in a grid also reorders its cells. Hidden/absolute children retain
/// their positioning; spans and alignment remain properties of their own items.
pub(crate) fn follow_layers(doc: &mut Document, parent: NodeId) -> Result<()> {
    if !doc.node(parent).and_then(|n| n.layout.as_ref()).is_some_and(|l| l.mode == figcraft_doc::LayoutMode::Grid) {
        return Ok(());
    }
    let kids = doc.get(parent)?.children.clone();
    for id in kids {
        let n = doc.get_mut(id)?;
        if n.visible && !n.child_layout.absolute {
            n.child_layout.grid_column = None;
            n.child_layout.grid_row = None;
        }
    }
    Ok(())
}
