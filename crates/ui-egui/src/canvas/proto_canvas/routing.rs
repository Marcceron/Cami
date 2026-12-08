//! Place prototype connections on the facing edges and fan them out at shared endpoints.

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
    bounds: [Rect; 2],
    points: [Pos2; 2],
    normals: [Vec2; 2],
}

/// Assign both sets of ports before clipping or filtering. Panning and selecting then leave any
/// paths that are still visible in the same places.
pub(super) fn routes(edges: impl IntoIterator<Item = Edge>) -> Vec<Connection> {
    let mut routes = Vec::new();
    let mut sources = Group::new();
    let mut destinations = Group::new();
    for (source, index, a, dest, b) in edges {
        let (from, to) = facing(a, b);
        let rank = routes.len();
        sources.entry((source, from)).or_default().push((rank, from.along(b.center())));
        destinations.entry((dest, to)).or_default().push((rank, to.along(a.center())));
        routes.push(Ports { source, index, bounds: [a, b], points: [a.center(), b.center()], normals: [from.normal(), to.normal()] });
    }
    for (end, groups) in [sources, destinations].into_iter().enumerate() {
        for ((_, side), mut members) in groups {
            members.sort_by(|(a, px), (b, qx)| px.total_cmp(qx).then_with(|| a.cmp(b)));
            let count = members.len();
            for (rank, (i, _)) in members.into_iter().enumerate() {
                let route = &mut routes[i];
                route.points[end] = side.port(route.bounds[end], rank, count);
            }
        }
    }
    routes
        .into_iter()
        .map(|Ports { source, index, bounds: [_, destination], points: [a, b], normals: [from, to] }| {
            let gap = (b - a).dot(from);
            let bend = if gap > 0.0 && from == -to { (gap * 0.44).min(140.0) } else { (gap.abs() * 0.42).clamp(14.0, 140.0) };
            Connection { source, index, destination, points: [a, a + from * bend, b + to * bend, b] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_fan_out_into_facing_edges_and_need_a_visible_endpoint() {
        let frame = |x, y| Rect::from_min_size(pos2(x, y), vec2(100.0, 80.0));
        let target = frame(180.0, 240.0);
        let routed = routes([(NodeId(3), 0, frame(220.0, 0.0), NodeId(9), target), (NodeId(2), 0, frame(180.0, 0.0), NodeId(9), target)]);
        let [right, left] = routed.as_slice() else { panic!("expected both connections") };
        assert_eq!(left.points[0].y, 80.0);
        assert_eq!(left.points[3].y, target.top());
        assert!(left.points[3].x < right.points[3].x, "arrival follows source order even with reverse insertion order");
        assert!(left.points[1].y > left.points[0].y && left.points[2].y < left.points[3].y);

        let middle = Rect::from_min_max(pos2(0.0, 110.0), pos2(400.0, 200.0));
        assert!(!left.has_endpoint_in(middle), "a crossing line does not keep itself visible");
        assert!(left.has_endpoint_in(frame(150.0, 20.0)), "one visible endpoint is enough");
        assert!(left.has_endpoint_in(target), "a visible destination is enough");
    }
}
