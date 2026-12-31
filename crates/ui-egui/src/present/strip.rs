//! A bounded, background-rendered scrolling surface for rectangular prototype screens.
//! Input still uses the scrolled document. Only moving frames use this surface.
use super::{Affine, Color32, NodeId, PaintKind, Presenter, Rect, ScrollPosition, Scroller, detail, layout::Layout, pos2};
use figcraft_color::BlendMode;

pub(super) struct Strip {
    pub rev: u64,
    id: NodeId,
    px: f64,
    fonts: u64,
    last: (f64, f64),
    surface: Option<Surface>,
}

struct Surface {
    fixed: Vec<NodeId>,
    width: f64,
    height: f64,
    worker: detail::DetailWorker,
    texture: Option<egui::TextureHandle>,
}

fn prepare(p: &Presenter, ctx: &egui::Context, l: &Layout, px: f64, (x, y): (f64, f64)) -> Option<Surface> {
    let id = p.current;
    let n = l.disp.node(id)?;
    let (rx, ry) = p.range(p.doc.as_ref()?, id);
    if (rx <= 0.0 && ry <= 0.0)
        || !n.clip
        || n.opacity != 1.0
        || !n.strokes.is_empty()
        || !n.effects.is_empty()
        || n.corners.radii != [0.0; 4]
        || !matches!(n.blend, BlendMode::Normal | BlendMode::PassThrough)
        || n.fills.iter().any(|f| !matches!(f.kind, PaintKind::Solid { .. }))
        || l.disp.world_transform(id).as_coeffs()[..4] != [1., 0., 0., 1.]
        || !p.media.is_empty()
        || figcraft_render::images::animation_clock(&l.disp, id, 0.).is_some()
    {
        return None;
    }
    let width = n.width + rx;
    let height = n.height + ry;
    let mut rect = l.disp.world_bounds(id)?;
    rect.x1 = rect.x0 + width;
    rect.y1 = rect.y0 + height;
    let scale = super::actions::texture_scale(ctx, rect, px);
    // Avoid a low-resolution strip on unusually long pages.
    if scale < px * 0.5 {
        return None;
    }
    let mut doc = l.disp.clone();
    let mut fixed = vec![];
    for run in l.disp.paint_runs(n) {
        for &c in &n.children[run] {
            let child = l.disp.node(c)?;
            if child.is_mask {
                return None;
            }
            match child.scroll_position {
                ScrollPosition::Sticky => return None,
                ScrollPosition::Fixed => {
                    if !child.visible {
                        continue;
                    }
                    // Backdrop effects and blend modes need the pixels underneath.
                    for layer in l.disp.subtree(c) {
                        let m = l.disp.node(layer)?;
                        if !matches!(m.blend, BlendMode::Normal | BlendMode::PassThrough)
                            || m.effects
                                .iter()
                                .any(|e| matches!(e.kind, figcraft_doc::EffectKind::BackgroundBlur(_) | figcraft_doc::EffectKind::Glass(_)))
                        {
                            return None;
                        }
                    }
                    fixed.push(c);
                    doc.node_mut(c)?.visible = false;
                }
                ScrollPosition::Scrolls => doc.node_mut(c)?.transform = Affine::translate((x, y)) * child.transform,
            }
        }
    }
    doc.node_mut(id)?.width = width;
    doc.node_mut(id)?.height = height;
    let mut worker = detail::DetailWorker::new(ctx);
    worker.submit(detail::Ask { doc, id, rect, scale, time: 0. });
    Some(Surface { fixed, width, height, worker, texture: None })
}

pub(super) fn draw(p: &mut Presenter, painter: &egui::Painter, ctx: &egui::Context, l: &Layout, px: f64, now: f64) -> bool {
    let id = p.current;
    let (x, y) = p.offset(Scroller::Frame(id));
    if p.anim.is_some() || cfg!(target_arch = "wasm32") {
        return false;
    }
    let fonts = figcraft_text::layout_generation();
    if p.strip.as_ref().is_none_or(|s| s.rev != p.rev || s.id != id || s.px != px || s.fonts != fonts) {
        p.strip = Some(Strip { rev: p.rev, id, px, fonts, last: (x, y), surface: prepare(p, ctx, l, px, (x, y)) });
    }
    let Some(strip) = p.strip.as_mut() else { return false };
    let Some(surface) = strip.surface.as_mut() else { return false };
    let moved = strip.last != (x, y);
    strip.last = (x, y);
    if let Some(answer) = surface.worker.poll()
        && let Some(image) = answer.image
    {
        surface.texture = Some(ctx.load_texture("prototype-scroll", image, egui::TextureOptions::LINEAR));
    }
    let Some(texture) = &surface.texture else { return false };
    if !moved
        || x < 0.
        || x + f64::from(l.screen.width()) / l.scale > surface.width + 0.01
        || y < 0.
        || y + f64::from(l.screen.height()) / l.scale > surface.height + 0.01
    {
        return false;
    }
    let tex = texture.id();
    let width = surface.width;
    let height = surface.height;
    let fixed = surface.fixed.clone();
    let Some(top) = fixed.iter().map(|&c| p.texture(ctx, &l.disp, c, px, now)).collect::<Option<Vec<_>>>() else { return false };
    let clip = painter.with_clip_rect(l.screen.intersect(l.clip));
    let mut r = l.screen;
    r.min.x -= (x * l.scale) as f32;
    r.max.x = r.min.x + (width * l.scale) as f32;
    r.min.y -= (y * l.scale) as f32;
    r.max.y = r.min.y + (height * l.scale) as f32;
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    clip.image(tex, r, uv, Color32::WHITE);
    for layer in top {
        clip.image(layer.tex.id(), l.place.rect(layer.bounds), uv, Color32::WHITE);
    }
    // Once motion stops, draw the normal exact-resolution frame, also used by transitions.
    ctx.request_repaint();
    true
}
