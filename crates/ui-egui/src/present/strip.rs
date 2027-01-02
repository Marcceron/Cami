//! A bounded, background-rendered scrolling surface for rectangular prototype screens.
//! Input still uses the scrolled document. Only moving frames use this surface.
use super::{Affine, Color32, NodeId, PaintKind, Presenter, Rect, ScrollPosition, Scroller, detail, layout::Layout, pos2};
use figcraft_color::BlendMode;
use std::sync::Arc;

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
    header: Option<Header>,
    foreground: Option<Arc<figcraft_doc::Document>>,
    last_move: Option<f64>,
}

struct Header {
    id: NodeId,
    origin: (f64, f64),
    width: f64,
    height: f64,
    kind: Patch,

    source: Option<Arc<egui::ColorImage>>,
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
    // A Retina screen can still scroll a long page at logical resolution.
    // Full-resolution detail is restored when movement ends.
    if scale < (px * 0.25).min(0.5) {
        return None;
    }
    let mut doc = l.disp.clone();
    let mut fixed = vec![];
    let mut header = None;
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
                        let blend = !matches!(m.blend, BlendMode::Normal | BlendMode::PassThrough);
                        if !blend && !figcraft_render::backdrop::has_effects(m) {
                            continue;
                        }
                        let [a, b, d, e, x0, y0] = m.transform.as_coeffs();
                        if layer != c
                            || !fixed.is_empty()
                            || header.is_some()
                            || [a, b, d, e] != [1., 0., 0., 1.]
                            || x0 < 0.
                            || y0 < 0.
                            || x0 + m.width > n.width
                            || y0 + m.height > n.height
                            || !l.disp.color_profile.is_srgb()
                        {
                            return None;
                        }
                        let kind = if blend {
                            // Cache a single isolated source, then blend just its footprint.
                            if !m.children.is_empty()
                                || !m.strokes.is_empty()
                                || !m.effects.is_empty()
                                || !matches!(m.kind, figcraft_doc::NodeKind::Rectangle | figcraft_doc::NodeKind::Frame)
                            {
                                return None;
                            }
                            Patch::Blend(None)
                        } else {
                            if m.opacity != 1.
                                || m.effects.len() != 1
                                || !(m.kind.is_frame_like() || matches!(m.kind, figcraft_doc::NodeKind::Rectangle))
                            {
                                return None;
                            }
                            match &m.effects.first()?.kind {
                                figcraft_doc::EffectKind::BackgroundBlur(b)
                                    if !b.is_progressive()
                                        && b.max_radius() >= 12.
                                        && m.transform == Affine::IDENTITY
                                        && m.width == n.width
                                        && m.corners.radii == [0.; 4] =>
                                {
                                    Patch::Uniform(b.max_radius())
                                }
                                _ => Patch::Backdrop,
                            }
                        };
                        header = Some(Header { id: c, origin: (x0, y0), width: m.width, height: m.height, kind, source: None, texture: None });
                    }
                    if !header.as_ref().is_some_and(|h| h.id == c && matches!(h.kind, Patch::Blend(_))) {
                        fixed.push(c);
                    }
                    doc.node_mut(c)?.visible = false;
                }
                // The strip draws all fixed layers last. If a scrolling layer
                // covers one, preserve paint order and its backdrop in one render.
                ScrollPosition::Scrolls if child.visible && (!fixed.is_empty() || header.is_some()) => return None,
                ScrollPosition::Scrolls => doc.node_mut(c)?.transform = Affine::translate((x, y)) * child.transform,
            }
        }
    }
    doc.node_mut(id)?.width = width;
    doc.node_mut(id)?.height = height;
    let mut worker = detail::DetailWorker::new(ctx);
    worker.submit(detail::Ask { doc, id, rect, scale, time: 0. });
    // Never shade glass twice. Keep the sharp artwork independent of the backdrop.
    let foreground = if let Some(h) = &header
        && !matches!(h.kind, Patch::Blend(_))
    {
        let mut clean = l.disp.clone();
        clean.node_mut(h.id)?.effects.clear();
        Some(Arc::new(clean))
    } else {
        None
    };
    Some(Surface { fixed, width, height, worker, texture: None, header, foreground, last_move: None })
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
        let image = Arc::new(image);
        if let Some(header) = surface.header.as_mut() {
            header.source = Some(image.clone());
        }
        surface.texture = Some(ctx.load_texture("prototype-scroll", image, egui::TextureOptions::LINEAR));
    }
    let Some(texture) = &surface.texture else { return false };
    let settling = surface.last_move.is_some_and(|at| now - at < 0.12);
    if (!moved && !settling)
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
    let blur = if let Some(header) = surface.header.as_mut() {
        if moved {
            let viewport = (f64::from(l.screen.width()) / l.scale, f64::from(l.screen.height()) / l.scale);
            let Some(patch) = header.sample(&l.disp, (width, height), viewport, (x, y), px) else {
                surface.last_move = None;
                return false;
            };
            if let Some(texture) = header.texture.as_mut() {
                texture.set(patch, egui::TextureOptions::LINEAR);
            } else {
                header.texture = Some(ctx.load_texture("scroll-backdrop", patch, egui::TextureOptions::LINEAR));
            }
        }
        header.texture.as_ref().map(|tex| (tex.id(), header.origin, header.width, header.height))
    } else {
        None
    };
    if moved {
        surface.last_move = Some(now);
    }
    let surface_move = surface.last_move;
    let fixed = surface.fixed.clone();
    let foreground = surface.foreground.clone();
    let Some(top) = fixed.iter().map(|&c| p.texture(ctx, foreground.as_deref().unwrap_or(&l.disp), c, px, now)).collect::<Option<Vec<_>>>() else {
        return false;
    };
    let clip = painter.with_clip_rect(l.screen.intersect(l.clip));
    let mut r = l.screen;
    r.min.x -= (x * l.scale) as f32;
    r.max.x = r.min.x + (width * l.scale) as f32;
    r.min.y -= (y * l.scale) as f32;
    r.max.y = r.min.y + (height * l.scale) as f32;
    let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
    clip.image(tex, r, uv, Color32::WHITE);
    if let Some((id, (left, top), w, h)) = blur {
        let v = |x: f64, y: f64| egui::vec2((x * l.scale) as f32, (y * l.scale) as f32);
        let rect = Rect::from_min_size(l.screen.min + v(left, top), v(w, h));
        clip.image(id, rect, uv, Color32::WHITE);
    }
    for layer in top {
        clip.image(layer.tex.id(), l.place.rect(layer.bounds), uv, Color32::WHITE);
    }
    // Once motion stops, draw the normal exact-resolution frame, also used by transitions.
    if let Some(at) = surface_move {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((at + 0.12 - now).clamp(0., 0.12)));
    } else {
        ctx.request_repaint();
    }
    true
}

enum Patch {
    Uniform(f64),
    Backdrop,
    Blend(Option<figcraft_render::Pixmap>),
}

impl Header {
    fn sample(&mut self, doc: &figcraft_doc::Document, page: (f64, f64), view: (f64, f64), offset: (f64, f64), px: f64) -> Option<egui::ColorImage> {
        use figcraft_render::{Pixmap, backdrop};
        let source = self.source.as_ref()?;
        if let Patch::Uniform(radius) = self.kind {
            return header_patch(source, page, view, offset, self.height, radius);
        }
        let n = doc.node(self.id)?;
        // Bound transient filter work independently of the page and Retina scale.
        let blend = matches!(self.kind, Patch::Blend(_));
        let budget: f64 = if blend { 180_000. } else { 18_000. };
        let scale = px.min((budget / (self.width * self.height)).sqrt()).min(if blend { 2. } else { 0.5 });
        let w = (self.width * scale).ceil() as u32;
        let h = (self.height * scale).ceil() as u32;
        let pad = backdrop::pad(n, scale);
        if w == 0 || h == 0 || w > 4096 || h > 4096 || (w + 2 * pad) * (h + 2 * pad) > 400_000 {
            return None;
        }
        let mut back = Pixmap::new(w + 2 * pad, h + 2 * pad)?;
        let progressive = n.effects.first().and_then(|e| e.blur()).filter(|b| b.is_progressive());
        let stride = back.width() as usize;
        let step = if progressive.is_some() { (self.width / f64::from(w), self.height / f64::from(h)) } else { (1. / scale, 1. / scale) };
        if progressive.is_some() {
            filtered_backdrop(&mut back, source, page, view, offset, self.origin, step, pad)?;
        } else {
            let [sw, sh] = source.size;
            let coord = |i: u32, start: f64| start + (f64::from(i) - f64::from(pad) + 0.5) / scale;
            let xs: Vec<_> = (0..back.width())
                .map(|i| {
                    let x = coord(i, self.origin.0);
                    (x >= 0. && x < view.0).then(|| (((offset.0 + x) * sw as f64 / page.0) as usize).min(sw - 1))
                })
                .collect();
            for (j, row) in back.data_mut().chunks_exact_mut(4 * stride).enumerate() {
                let y = coord(j as u32, self.origin.1);
                if y < 0. || y >= view.1 {
                    continue;
                }
                let sy = (((offset.1 + y) * sh as f64 / page.1) as usize).min(sh - 1);
                for (dst, x) in row.chunks_exact_mut(4).zip(&xs) {
                    let Some(x) = x else { continue };
                    let c = sample_interior(source, *x, sy);
                    if c.a() != 255 {
                        return None;
                    }
                    dst.copy_from_slice(&c.to_array());
                }
            }
        }
        if let Patch::Blend(cache) = &mut self.kind {
            if cache.is_none() {
                let bounds = doc.world_bounds(self.id)?;
                let view = figcraft_render::View { origin: (bounds.x0, bounds.y0), scale, width: w, height: h };
                *cache = Some(figcraft_render::render_alone(doc, self.id, &view, figcraft_render::Alone::Plain, false)?);
            }
            figcraft_render::paint::composite(&mut back, (0, 0), cache.as_ref()?, n.opacity, n.blend);
            return Some(crate::render_worker::screen_image(&back, doc.color_profile));
        }
        let shape = backdrop::outline(doc, n)?;
        let mut effect = backdrop::effects(
            n,
            backdrop::EffectFrame { shape: &shape, back: &back, pad, size: (w, h), xf: Affine::scale_non_uniform(1. / step.0, 1. / step.1), scale },
        )?;
        // Leave the sharp end to the page texture. An opaque, downsampled copy would
        // pixelate even a zero-radius region until scrolling stops.
        if let Some(b) = progressive {
            let blur = b.sanitized();
            let point = |(x, y): (f64, f64)| figcraft_geom::Point::new(x * f64::from(w), y * f64::from(h));
            let a = point(blur.start);
            let axis = point(blur.end) - a;
            let len = axis.hypot2();
            let low = blur.start_radius.min(blur.radius) * scale * 0.5;
            let span = (blur.start_radius - blur.radius).abs() * scale * 0.5;
            if low < 1. && span >= 0.05 && len > 1e-12 {
                for (y, row) in effect.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
                    let start = (y + pad as usize) * stride + pad as usize;
                    let src = back.data().get(start * 4..(start + w as usize) * 4)?;
                    for (x, (dst, raw)) in row.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0).enumerate() {
                        let at = figcraft_geom::Point::new(x as f64 + 0.5, y as f64 + 0.5);
                        let t = ((at - a).dot(axis) / len).clamp(0., 1.);
                        let sigma = (blur.start_radius * (1. - t) + blur.radius * t) * scale * 0.5;
                        if sigma >= 1. {
                            continue;
                        }
                        let sharp = (f64::from(dst[3]) * (1. - sigma)).round() as u16;
                        let alpha = dst[3].saturating_sub(sharp as u8);
                        for (c, base) in dst.iter_mut().zip(raw) {
                            *c = c.saturating_sub(((u16::from(*base) * sharp + 127) / 255) as u8).min(alpha);
                        }
                    }
                }
            }
        }
        Some(crate::render_worker::screen_image(&effect, doc.color_profile))
    }
}

// A single nearest texel aliases fine details as they scroll past the fixed
// filter grid. Integrate the footprint at the same fractional offset as the
// page texture. Limit the footprint so extreme zoom never stalls the UI.
struct Footprint {
    first: usize,
    weights: [u16; 9],
    count: usize,
}

impl Footprint {
    fn new(center: f64, width: f64, dimension: usize) -> Self {
        let span = width.clamp(1., 8.);
        let left = (center - span * 0.5).clamp(0., (dimension as f64 - span).max(0.));
        let first = left.floor() as usize;
        let mut weights = [0; 9];
        let mut previous = 0;
        let mut count = 0;
        for (i, w) in weights.iter_mut().enumerate() {
            let cumulative = (((first + i + 1) as f64 - left) * 256. / span).round().min(256.) as u16;
            *w = cumulative - previous;
            count += 1;
            if cumulative == 256 {
                break;
            }
            previous = cumulative;
        }
        Self { first, weights, count }
    }

    fn taps(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.weights.iter().take(self.count).enumerate().map(|(i, w)| (self.first + i, u32::from(*w)))
    }
}

fn filtered_backdrop(
    back: &mut figcraft_render::Pixmap,
    source: &egui::ColorImage,
    page: (f64, f64),
    view: (f64, f64),
    offset: (f64, f64),
    origin: (f64, f64),
    step: (f64, f64),
    pad: u32,
) -> Option<()> {
    let [sw, sh] = source.size;
    let (sx, sy) = (sw as f64 / page.0, sh as f64 / page.1);
    let stride = back.width() as usize;
    let center = |i: usize| i as f64 - pad as f64 + 0.5;
    let xs: Vec<_> = (0..stride)
        .map(|i| {
            let x = origin.0 + center(i) * step.0;
            (0. <= x && x < view.0).then(|| Footprint::new((offset.0 + x) * sx, step.0 * sx, sw))
        })
        .collect();
    for (j, row) in back.data_mut().chunks_exact_mut(stride * 4).enumerate() {
        let y = origin.1 + center(j) * step.1;
        if y < 0. || y >= view.1 {
            continue;
        }
        let ys = Footprint::new((offset.1 + y) * sy, step.1 * sy, sh);
        for (dst, x) in row.chunks_exact_mut(4).zip(&xs) {
            let Some(xs) = x else { continue };
            let mut sum = [0u32; 3];
            for (iy, wy) in ys.taps() {
                for (ix, wx) in xs.taps() {
                    let c = sample_interior(source, ix, iy);
                    if c.a() != 255 {
                        return None;
                    }
                    let weight = wx * wy;
                    sum[0] += weight * u32::from(c.r());
                    sum[1] += weight * u32::from(c.g());
                    sum[2] += weight * u32::from(c.b());
                }
            }
            let [r, g, b] = sum.map(|v| ((v + 32768) >> 16) as u8);
            dst.copy_from_slice(&[r, g, b, 255]);
        }
    }
    Some(())
}

// The renderer rounds the allocation up. A fractional right/bottom edge
// can have partial alpha even on a solid page. Sample the last complete
// texel instead, keeping the transparency check for actual page content.
fn sample_interior(source: &egui::ColorImage, x: usize, y: usize) -> Color32 {
    let [w, h] = source.size;
    source[(x.min(w.saturating_sub(2)), y.min(h.saturating_sub(2)))]
}

// During motion only, sample the cached page at six pixels per blur sigma.
// The transparent margin reproduces the screen clip. Dividing by coverage
// prevents the unblurred page from showing through at the upper edge.
fn header_patch(
    source: &egui::ColorImage,
    page: (f64, f64),
    view: (f64, f64),
    offset: (f64, f64),
    height: f64,
    radius: f64,
) -> Option<egui::ColorImage> {
    let step = radius / 12.;
    let w = (view.0 / step).ceil() as usize;
    let h = (height / step).ceil() as usize;
    if w == 0 || h == 0 || w > 4096 || h > 1024 || w * h > 128 * 1024 {
        return None;
    }
    let [sw, sh] = source.size;
    let pad = 20;
    let stride = w + 2 * pad;
    let mut pix = figcraft_render::Pixmap::new(stride as u32, (h + 2 * pad) as u32)?;
    let (sx, sy) = (sw as f64 / page.0, sh as f64 / page.1);
    let (dx, dy) = (view.0 / w as f64, height / h as f64);
    for j in 0..h + pad {
        if (j as f64 + 0.5) * dy >= view.1 {
            break;
        }
        for i in 0..w {
            let mut sum = [0u16; 3];
            for oy in [0.125, 0.375, 0.625, 0.875] {
                let y = ((offset.1 + (j as f64 + oy) * dy) * sy) as usize;
                for ox in [0.125, 0.375, 0.625, 0.875] {
                    let x = ((offset.0 + (i as f64 + ox) * dx) * sx) as usize;
                    let c = sample_interior(source, x, y);
                    if c.a() != 255 {
                        return None;
                    }
                    sum[0] += u16::from(c.r());
                    sum[1] += u16::from(c.g());
                    sum[2] += u16::from(c.b());
                }
            }
            let [r, g, b] = sum.map(|v| ((v + 8) / 16) as u8);
            let k = ((j + pad) * stride + i + pad) * 4;
            pix.data_mut()[k..k + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    figcraft_render::fx::blur(&mut pix, 6.);
    let mut image = egui::ColorImage::filled([w, h], Color32::BLACK);
    for j in 0..h {
        for i in 0..w {
            let k = ((j + pad) * stride + i + pad) * 4;
            let rgba = &pix.data()[k..k + 4];
            let a = u32::from(rgba[3]).max(1);
            let channel = |v| ((u32::from(v) * 255 + a / 2) / a).min(255) as u8;
            image[(i, j)] = Color32::from_rgb(channel(rgba[0]), channel(rgba[1]), channel(rgba[2]));
        }
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::present::{FULL, PresentScale, layout};
    use figcraft_doc::{Blur, Document, Effect, EffectKind, NodeKind};

    #[test]
    fn a_fixed_blurred_header_uses_the_scroll_surface_and_tracks_the_page() {
        let mut doc = Document::new("Scroll");
        let page = doc.first_page().unwrap();
        let frame = doc.create(page, NodeKind::Frame, "Page", 0., 0., 400., 1600.).unwrap();
        doc.node_mut(frame).unwrap().clip = true;
        let bar = doc.create(frame, NodeKind::Frame, "Bar", 0., 0., 400., 60.).unwrap();
        let node = doc.node_mut(bar).unwrap();
        node.scroll_position = ScrollPosition::Fixed;
        node.effects.push(Effect { visible: true, kind: EffectKind::BackgroundBlur(Blur::uniform(80.)) });
        let mut p = Presenter::new(frame);
        p.doc = Some(doc);
        p.view.scale = PresentScale::FitWidth;
        let ctx = crate::framework::headless_context();
        let l = layout(&mut p, Rect::from_min_max(pos2(0., 0.), pos2(400., 400.)), FULL, 1.).unwrap();
        let surface = prepare(&p, &ctx, &l, 1., (0., 0.)).unwrap();
        assert!(surface.header.is_some());
        let mut image = egui::ColorImage::filled([400, 1600], Color32::WHITE);
        image.pixels[400 * 800..].fill(Color32::BLACK);
        let sample = |y| header_patch(&image, (400., 1600.), (400., 400.), (0., y), 60., 80.).unwrap();
        assert_eq!(sample(0.)[(0, 0)], Color32::WHITE);
        assert_eq!(sample(900.)[(0, 0)], Color32::BLACK);
        let mid = sample(770.)[(30, 4)].r();
        assert!((30..210).contains(&mid));
    }

    #[test]
    fn fixed_effects_follow_the_cached_page_without_baking_in_the_foreground() {
        use figcraft_color::Paint;
        use figcraft_doc::{BlurType, Glass};
        for effect in [
            Some(EffectKind::Glass(Glass::default())),
            Some(EffectKind::BackgroundBlur(Blur { radius: 30., blur_type: BlurType::Progressive, ..Default::default() })),
            None,
        ] {
            let mut doc = Document::new("Motion");
            let page = doc.first_page().unwrap();
            let frame = doc.create(page, NodeKind::Frame, "Page", 0., 0., 400., 1600.).unwrap();
            doc.node_mut(frame).unwrap().clip = true;
            let bar = doc.create(frame, NodeKind::Frame, "Bar", 20., 20., 360., 60.).unwrap();
            let node = doc.node_mut(bar).unwrap();
            node.scroll_position = ScrollPosition::Fixed;
            node.fills = vec![Paint::solid(figcraft_color::Color::new(1., 0., 0., 1.))];
            if let Some(kind) = effect {
                node.effects.push(Effect { visible: true, kind });
            } else {
                node.blend = BlendMode::Multiply;
            }
            let mut p = Presenter::new(frame);
            p.doc = Some(doc);
            p.view.scale = PresentScale::FitWidth;
            let ctx = crate::framework::headless_context();
            let l = layout(&mut p, Rect::from_min_max(pos2(0., 0.), pos2(400., 400.)), FULL, 1.).unwrap();
            let surface = prepare(&p, &ctx, &l, 1., (0., 0.)).unwrap();
            let mut header = surface.header.unwrap();
            let mut image = egui::ColorImage::filled([400, 1600], Color32::WHITE);
            image.pixels[400 * 800..].fill(Color32::BLACK);
            header.source = Some(Arc::new(image));
            let mut sample = |y| {
                let img = header.sample(&l.disp, (400., 1600.), (400., 400.), (0., y), 1.).unwrap();
                img[(img.width() / 2, img.height() / 2)]
            };
            let light = sample(0.);
            assert!(light.r() > sample(900.).r());
            if matches!(header.kind, Patch::Blend(_)) {
                assert!(surface.fixed.is_empty() && light.r() > light.g());
            } else {
                assert!(surface.foreground.unwrap().node(bar).unwrap().effects.is_empty());
                assert_eq!(light.r(), light.g());
            }
        }
    }

    #[test]
    fn progressive_scroll_preserves_the_sharp_end_in_both_directions() {
        let mut doc = Document::new("Blur");
        let page = doc.first_page().unwrap();
        let bar = doc.create(page, NodeKind::Frame, "Header", 0., 0., 400., 80.).unwrap();
        let mut header = Header {
            id: bar,
            origin: (0., 0.),
            width: 400.,
            height: 80.,
            kind: Patch::Backdrop,
            source: Some(Arc::new(egui::ColorImage::filled([400, 400], Color32::WHITE))),
            texture: None,
        };
        for (start_radius, radius, top, bottom) in [(0., 32., 0, 255), (32., 0., 255, 0)] {
            let blur = Blur { start_radius, radius, blur_type: figcraft_doc::BlurType::Progressive, start: (0.5, 0.25), end: (0.5, 0.75) };
            doc.node_mut(bar).unwrap().effects = vec![Effect { kind: EffectKind::BackgroundBlur(blur), visible: true }];
            let img = header.sample(&doc, (400., 400.), (400., 200.), (0., 25.), 2.).unwrap();
            assert_eq!(img[(100, 4)].a(), top);
            assert_eq!(img[(100, 35)].a(), bottom);
        }
    }

    #[test]
    fn slow_scroll_does_not_flash_thin_lines_under_progressive_blur() {
        let mut doc = Document::new("Scroll");
        let page = doc.first_page().unwrap();
        let bar = doc.create(page, NodeKind::Frame, "Header", 0., 0., 160., 60.).unwrap();
        let mut header = Header { id: bar, origin: (0., 0.), width: 160., height: 60., kind: Patch::Backdrop, source: None, texture: None };
        for horizontal in [false, true] {
            let mut src = egui::ColorImage::filled([400, 400], Color32::WHITE);
            for (i, c) in src.pixels.iter_mut().enumerate() {
                if (if horizontal { i % 400 } else { i / 400 }) % 2 == 0 {
                    *c = Color32::BLACK;
                }
            }
            header.source = Some(Arc::new(src));
            let blur = Blur { start_radius: 80., radius: 0., blur_type: figcraft_doc::BlurType::Progressive, ..Default::default() };
            doc.node_mut(bar).unwrap().effects = vec![Effect { kind: EffectKind::BackgroundBlur(blur), visible: true }];
            let mut samples = Vec::new();
            for i in 0..=8 {
                let delta = i as f64 / 4.;
                let offset = if horizontal { (delta, 0.) } else { (0., delta) };
                let img = header.sample(&doc, (400., 400.), (200., 200.), offset, 2.).unwrap();
                samples.push(img[(40, 10)].r());
            }
            eprintln!("horizontal={horizontal} {samples:?}");
            assert!(samples.iter().all(|v| v.abs_diff(127) <= 5), "{samples:?}");
        }
    }

    #[test]
    fn fractional_texture_edges_do_not_disable_blur_on_an_opaque_page() {
        let mut image = egui::ColorImage::filled([401, 801], Color32::WHITE);
        for y in 0..801 {
            image[(400, y)] = Color32::TRANSPARENT;
        }
        for x in 0..401 {
            image[(x, 800)] = Color32::TRANSPARENT;
        }
        let sample = |image: &egui::ColorImage| header_patch(image, (400., 800.), (400., 400.), (0., 400.), 400., 24.);
        assert!(sample(&image).unwrap().pixels.iter().all(|c| *c == Color32::WHITE));
        image.pixels[401 * 550..401 * 600].fill(Color32::TRANSPARENT);
        assert!(sample(&image).is_none());
    }
}
