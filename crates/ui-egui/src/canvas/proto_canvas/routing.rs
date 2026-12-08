//! Fan prototype curves out at their sources and join them at a single port per destination.

use std::collections::HashMap;

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use figcraft_doc::NodeId;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    fn normal(self) -> Vec2 {
        match self {
            Self::Left => vec2(-1.0, 0.0),
            Self::Right => vec2(1.0, 0.0),
            Self::Top => vec2(0.0, -1.0),
            Self::Bottom => vec2(0.0, 1.0),
        }
    }

    fn along(self, p: Pos2) -> f32 {
        if matches!(self, Self::Left | Self::Right) { p.y } else { p.x }
    }

    fn port(self, bounds: Rect, rank: usize, count: usize) -> Pos2 {
        let length = (self.along(bounds.max) - self.along(bounds.min)).max(0.0);
        let step = (length * 0.8 / count as f32).min(22.0);
        let offset = (rank as f32 - (count - 1) as f32 * 0.5) * step;
        let center = bounds.center();
        match self {
            Self::Left => pos2(bounds.left(), center.y + offset),
            Self::Right => pos2(bounds.right(), center.y + offset),
            Self::Top => pos2(center.x + offset, bounds.top()),
            Self::Bottom => pos2(center.x + offset, bounds.bottom()),
        }
    }
}

fn facing(a: Rect, b: Rect) -> (Side, Side) {
    let delta = b.center() - a.center();
    if a == b {
        return (Side::Right, Side::Top);
    }
    let horizontal_gap = (b.left() - a.right()).max(a.left() - b.right());
    let vertical_gap = (b.top() - a.bottom()).max(a.top() - b.bottom());
    let horizontal = if horizontal_gap > 0.0 || vertical_gap > 0.0 { horizontal_gap >= vertical_gap } else { delta.x.abs() >= delta.y.abs() };
    if horizontal {
        if delta.x >= 0.0 { (Side::Right, Side::Left) } else { (Side::Left, Side::Right) }
    } else if delta.y >= 0.0 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

pub(super) struct Connection {
    pub source: NodeId,
    pub index: usize,
    pub destination_id: NodeId,
    pub destination: Rect,
    pub points: [Pos2; 4],
}

impl Connection {
    pub(super) fn has_endpoint_in(&self, viewport: Rect) -> bool {
        viewport.contains(self.points[0]) || viewport.contains(self.points[3])
    }
}

type Edge = (NodeId, usize, Rect, NodeId, Rect);
type Group = HashMap<(NodeId, Side), Vec<(usize, f32)>>;

struct Ports {
    source: NodeId,
    index: usize,
    destination_id: NodeId,
    source_bounds: Rect,
    destination: Rect,
    start: Pos2,
    leave: Side,
}

/// Choose the destination's entry edge by the incoming routes that favor it. Assign ports
/// before clipping or filtering so the shared arrow stays put as routes appear and disappear.
pub(super) fn routes(edges: impl IntoIterator<Item = Edge>) -> Vec<Connection> {
    let mut routes = Vec::new();
    let mut sources = Group::new();
    let mut arrivals: HashMap<NodeId, [usize; 4]> = HashMap::new();
    for (source, index, a, dest, b) in edges {
        let (from, to) = facing(a, b);
        let rank = routes.len();
        sources.entry((source, from)).or_default().push((rank, from.along(b.center())));
        arrivals.entry(dest).or_default()[to as usize] += 1;
        routes.push(Ports { source, index, destination_id: dest, source_bounds: a, destination: b, start: a.center(), leave: from });
    }
    for ((_, side), mut members) in sources {
        members.sort_by(|(a, px), (b, qx)| px.total_cmp(qx).then_with(|| a.cmp(b)));
        let count = members.len();
        for (rank, (i, _)) in members.into_iter().enumerate() {
            let route = &mut routes[i];
            route.start = side.port(route.source_bounds, rank, count);
        }
    }
    routes
        .into_iter()
        .map(|Ports { source, index, destination_id, destination, start: a, leave, .. }| {
            let votes = arrivals[&destination_id];
            let side = Side::ALL.into_iter().max_by_key(|s| votes[*s as usize]).unwrap_or(Side::Left);
            let b = side.port(destination, 0, 1);
            let (from, to) = (leave.normal(), side.normal());
            let gap = (b - a).dot(from);
            let bend = if gap > 0.0 && from == -to { (gap * 0.44).min(140.0) } else { (gap.abs() * 0.42).clamp(14.0, 140.0) };
            Connection { source, index, destination_id, destination, points: [a, a + from * bend, b + to * bend, b] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_share_a_destination_port_and_need_a_visible_endpoint() {
        let frame = |x, y| Rect::from_min_size(pos2(x, y), vec2(100.0, 80.0));
        let target = frame(180.0, 240.0);
        let routed = routes([
            (NodeId(3), 0, frame(220.0, 0.0), NodeId(9), target),
            (NodeId(2), 0, frame(180.0, 0.0), NodeId(9), target),
            (NodeId(4), 0, frame(40.0, 240.0), NodeId(9), target),
            (NodeId(3), 1, frame(220.0, 0.0), NodeId(10), frame(370.0, 240.0)),
        ]);
        let [right, left, across, separate] = routed.as_slice() else { panic!("expected all connections") };
        assert_eq!(left.points[0].y, 80.0);
        assert_eq!(left.points[3], target.center_top());
        assert_eq!(left.points[3], right.points[3]);
        assert_eq!(left.points[3], across.points[3], "routes from different edges share the arrow");
        assert_ne!(left.points[0], right.points[0], "routes still start at their respective sources");
        assert_ne!(left.points[3], separate.points[3]);
        assert!(left.points[1].y > left.points[0].y && left.points[2].y < left.points[3].y);

        let middle = Rect::from_min_max(pos2(0.0, 110.0), pos2(400.0, 200.0));
        assert!(!left.has_endpoint_in(middle), "a crossing line does not keep itself visible");
        assert!(left.has_endpoint_in(frame(150.0, 20.0)), "one visible endpoint is enough");
        assert!(left.has_endpoint_in(target), "a visible destination is enough");
    }
}
