use super::actions::texture_scale;
use super::layout::{Layout, Place, hotspots};
use super::transition::{SmartPlan, interpolate, transition_frames};
use super::{
    ACCENT, Color32, CornerRadius, FLASH_SECS, NodeId, OverlayState, Pos2, Presenter, Rect, Stroke, StrokeKind, Transition, Vec2, pos2, vec2,
};

pub(super) fn draw(p: &mut Presenter, painter: &egui::Painter, ctx: &egui::Context, l: &Layout, now: f64) {
    let ppp = f64::from(ctx.pixels_per_point());
    let px = l.scale * ppp;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    // While Smart Animate plays every frame is rendered from both screens, so the screen it lands
    // on is only rendered once it is shown: rendered up front, it would hold up the transition's
    // first frames.
    let smart = p.anim.as_ref().is_some_and(|a| matches!(a.transition, Transition::SmartAnimate) && (now - a.start) / a.dur.max(1e-3) < 1.0);
    #[cfg(test)]
    {
        p.motion_patch_pixels = 0;
    }
    let nested = std::mem::take(&mut p.nested_moved);
    let scrolling =
        if nested { p.anim.is_none() && nested_frame(p, painter, ctx, l, px, now) } else { super::strip::draw(p, painter, ctx, l, px, now) };
    let to_tex = if smart || scrolling { None } else { p.screen_texture(ctx, &l.disp, px, now) };
    // Transition progress.
    let mut drawn = scrolling;
    if let Some(a) = &p.anim {
        let raw = ((now - a.start) / a.dur.max(1e-3)).clamp(0.0, 1.0);
        if raw >= 1.0 {
            p.anim = None;
        } else {
            ctx.request_repaint();
            let e = a.easing.eval(raw);
            let from_place = a.from_doc.world_bounds(a.from_frame).map(|fb| Place::centered(fb, l.screen.center(), l.scale));
            if matches!(a.transition, Transition::SmartAnimate) {
                drawn = smart_frame(p, painter, ctx, l, e, now);
            } else if let (Some(ft), Some(to), Some(fp)) = (&a.from_tex, &to_tex, from_place) {
                let f = transition_frames(a.transition, e as f32);
                let from_rect = fp.rect(ft.bounds);
                let from_frame_rect = a.from_doc.world_bounds(a.from_frame).map(|b| fp.rect(b)).unwrap_or(from_rect);
                let to_rect = l.place.rect(to.bounds);
                let off = |r: Rect, o: (f32, f32)| vec2(r.width() * o.0, r.height() * o.1);
                // Without a device a dissolve shows both frames whole; on one, the screen clips.
                let dissolve_both = l.device.is_none() && matches!(a.transition, Transition::Dissolve);
                let clip = painter.with_clip_rect(if dissolve_both { l.screen.union(from_frame_rect) } else { l.screen });
                let draw_from = |p: &egui::Painter| {
                    if f.from_alpha > 0.0 {
                        p.image(ft.tex.id(), from_rect.translate(off(from_frame_rect, f.from_off)), uv, Color32::WHITE.gamma_multiply(f.from_alpha));
                    }
                };
                let draw_to = |p: &egui::Painter| {
                    p.image(to.tex.id(), to_rect.translate(off(l.screen, f.to_off)), uv, Color32::WHITE.gamma_multiply(f.to_alpha));
                };
                if f.from_on_top {
                    draw_to(&clip);
                    draw_from(&clip);
                } else {
                    draw_from(&clip);
                    draw_to(&clip);
                }
                drawn = true;
            }
        }
    }
    // A Smart Animate that couldn't render its frame shows the screen it lands on.
    let to_tex = if !drawn && smart { p.screen_texture(ctx, &l.disp, px, now) } else { to_tex };
    if !drawn && let Some(to) = &to_tex {
        let on_clip = painter.with_clip_rect(l.clip);
        // A frame too big for one texture at device scale is drawn from a smaller one: the part in
        // view is drawn from a texture at device scale instead. The detail REPLACES that part of the
        // whole-frame texture (the base is drawn only around it): both start from a transparent
        // pixmap, so drawn over it a translucent layer would count twice.
        let shown = l.clip.intersect(l.place.rect(to.bounds));
        let mut detail = None;
        if shown.is_positive() {
            let (a, b) = (l.place.page(shown.min), l.place.page(shown.max));
            let visible = figcraft_geom::Rect::new(a.x, a.y, b.x, b.y);
            // A zoom, a resize or any other change of the view moves it too: the detail is rendered
            // once it is still (a frame is asked for then, as nothing else may draw one).
            let changed = p.last_view.replace((visible, px)).is_some_and(|(v, s)| !same_view(v, visible) || s != px);
            if changed {
                ctx.request_repaint();
            }
            let moving = changed || p.fling.is_some() || p.drag_scroll.is_some() || p.wheel.is_some();
            detail = p.detail_texture(ctx, &l.disp, p.current, px, to.bounds, visible, moving, now);
        }
        // One shift for both, so the detail (on the frame texture's pixel grid) stays in line.
        let base = l.place.rect(to.bounds);
        let shift = to_pixel(base.min, ppp);
        let detail = detail.map(|d| (sized(l.place.rect(d.bounds).translate(shift), &d.tex, ppp), d));
        let hole = detail.as_ref().map(|(r, _)| l.clip.intersect(*r));
        let whole = sized(base.translate(shift), &to.tex, ppp);
        for part in base_parts(l.clip, hole) {
            painter.with_clip_rect(part).image(to.tex.id(), whole, uv, Color32::WHITE);
        }
        if let Some((r, d)) = detail {
            on_clip.image(d.tex.id(), r, uv, Color32::WHITE);
        }
    }
    // Overlays (each with its background and opening transition); closing ones run it backwards.
    let mut ovs: Vec<(f64, OverlayState)> =
        p.overlays.iter().map(|o| (if o.dur > 0.0 { ((now - o.opened) / o.dur).clamp(0.0, 1.0) } else { 1.0 }, o.clone())).collect();
    let mut placed: Vec<(NodeId, Place, Rect)> = l.overlays.clone();
    for ((at, o), pl) in p.closing.iter().zip(l.closing.iter()) {
        if now - at >= o.dur {
            continue;
        }
        ovs.insert(0, (1.0 - ((now - at) / o.dur.max(1e-3)).clamp(0.0, 1.0), o.clone()));
        placed.insert(0, *pl);
    }
    let on_screen = painter.with_clip_rect(l.screen);
    let mut layers = Vec::new();
    if placed.is_empty() {
        p.overlay_texture = None;
    }
    for ((raw, o), (id, place, orect)) in ovs.iter().zip(placed.iter()) {
        let raw = *raw;
        if raw < 1.0 {
            ctx.request_repaint();
        }
        let e = o.easing.eval(raw) as f32;
        let f = if matches!(o.transition, Transition::Instant) {
            transition_frames(Transition::Dissolve, 1.0)
        } else {
            transition_frames(o.transition, e)
        };
        if let Some(bgc) = o.background {
            let c = crate::theme::doc_c32(ctx, bgc);
            on_screen.rect_filled(l.screen, CornerRadius::ZERO, c.gamma_multiply(raw as f32));
        }
        let offset = vec2(orect.width() * f.to_off.0, orect.height() * f.to_off.1);
        let at = l.place.page(place.origin + offset);
        let by = (at.x - place.page_min.0, at.y - place.page_min.1);
        let tint = o.background.map(|c| c.with_alpha(c.a * raw as f32));
        layers.push(OverlayLayer { id: *id, by, tint, alpha: f.to_alpha });
        let tex = overlay_texture(p, ctx, l, &layers, px).or_else(|| p.texture(ctx, &l.disp, *id, px, now));
        if let Some(tex) = tex {
            let r = place.rect(tex.bounds);
            let r = sized(r.translate(to_pixel(r.min, ppp)), &tex.tex, ppp).translate(offset);
            on_screen.image(tex.tex.id(), r, uv, Color32::WHITE.gamma_multiply(f.to_alpha));
        }
    }
    if p.anim.is_none() && !(nested && scrolling) {
        p.anim_tex = None;
        p.anim_renderer.clear();
    }
    // Finished closing animations go (after drawing, so they stayed paired with the layout).
    p.closing.retain(|(at, o)| now - at < o.dur);
    // Hotspot flash after a click on nothing.
    if now < p.flash_until {
        let (root, place, clip) = l.active(p.current);
        let a = ((p.flash_until - now) / FLASH_SECS) as f32;
        for (_, r) in hotspots(&l.disp, root, &place, clip) {
            painter.rect_filled(r, CornerRadius::same(4), ACCENT.gamma_multiply(0.25 * a));
            painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.5, ACCENT.gamma_multiply(a)), StrokeKind::Outside);
        }
        ctx.request_repaint();
    }
}

/// A variant animates in the scrolling page's coordinates. Apply the current offset
/// to both endpoints so the scroll itself is never eased by the transition.
pub(super) fn smart_document(p: &mut Presenter, l: &Layout, e: f64) -> Option<super::Document> {
    let a = p.anim.as_mut()?;
    if a.plan.as_ref().is_none_or(|(rev, _)| *rev != p.rev) {
        if a.from_frame == p.current
            && let Some(source) = &a.scroll_source
        {
            a.from_doc = super::scroll::apply_scroll(source, &p.scroll);
        }
        a.plan = Some((p.rev, SmartPlan::new(&a.from_doc, a.from_frame, &l.disp, p.current)));
    }
    let (_, plan) = a.plan.as_ref()?;
    Some(interpolate(&a.from_doc, a.from_frame, &l.disp, p.current, e, plan))
}

/// One frame of a Smart Animate at eased progress `e`, drawn from both screens; whether it drew.
/// Native resolution is preserved by default. In performance mode, a slow frame lowers the next
/// frames' resolution. The transition's clock starts
/// once its first frame is ready.
fn smart_frame(p: &mut Presenter, painter: &egui::Painter, ctx: &egui::Context, l: &Layout, e: f64, now: f64) -> bool {
    let px = l.scale * f64::from(ctx.pixels_per_point());
    #[cfg(not(target_arch = "wasm32"))]
    let t0 = std::time::Instant::now();
    let Some(tmp) = smart_document(p, l, e) else { return false };
    let bounds = figcraft_render::export_bounds(&tmp, p.current).and_then(|bounds| {
        let visible = l.screen.intersect(painter.clip_rect());
        if !visible.is_positive() {
            return None;
        }
        let (a, b) = (l.place.page(visible.min), l.place.page(visible.max));
        let crop = bounds.intersect(figcraft_geom::Rect::new(a.x, a.y, b.x, b.y));
        (crop.width() > 0.0 && crop.height() > 0.0).then_some(crop)
    });
    // Crop before applying the texture budget so a long page does not sacrifice visible detail.
    // Quality mode keeps the native pixel scale; performance mode may trade resolution for time.
    let detail = if p.view.high_quality_animation { 1.0 } else { p.anim_detail };
    let mut drawn = false;
    if let Some(b) = bounds
        && let Some((tex, b)) = motion_texture(p, ctx, tmp, b, texture_scale(ctx, b, px) * detail, now)
    {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.with_clip_rect(l.screen).image(tex.id(), l.place.rect(b), uv, Color32::WHITE);
        drawn = true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
    #[cfg(target_arch = "wasm32")]
    let ms: Option<f64> = None;
    #[cfg(test)]
    let ms = p.anim_cost.map(|cost| cost(detail)).or(ms);
    if let Some(ms) = ms {
        p.render_ms = ms;
        p.anim_detail = next_anim_detail(detail, ms);
    }
    // The transition starts once its first frame is ready: the time that frame took (with the work
    // of the click that started it) would otherwise be cut from the start of the motion, where a
    // spring moves fastest. A drag sets its own progress.
    if let Some(a) = p.anim.as_mut()
        && !a.shown
    {
        a.shown = true;
        if a.follow.is_none()
            && let Some(ms) = ms
        {
            a.start = now + ms / 1000.0;
        }
    }
    drawn
}

/// Carousels move inside the screen. Keep the static surroundings and update only changed pixels.
fn nested_frame(p: &mut Presenter, painter: &egui::Painter, ctx: &egui::Context, l: &Layout, px: f64, now: f64) -> bool {
    let Some(bounds) = figcraft_render::export_bounds(&l.disp, p.current) else { return false };
    let visible = l.clip.intersect(painter.clip_rect());
    let (a, b) = (l.place.page(visible.min), l.place.page(visible.max));
    let crop = bounds.intersect(figcraft_geom::Rect::new(a.x, a.y, b.x, b.y));
    if crop.width() <= 0. || crop.height() <= 0. {
        return false;
    }
    let Some((tex, actual)) = motion_texture(p, ctx, l.disp.clone(), crop, texture_scale(ctx, crop, px), now) else { return false };
    painter.with_clip_rect(visible).image(tex.id(), l.place.rect(actual), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
    ctx.request_repaint();
    true
}

fn motion_texture(
    p: &mut Presenter,
    ctx: &egui::Context,
    doc: figcraft_doc::Document,
    bounds: figcraft_geom::Rect,
    scale: f64,
    now: f64,
) -> Option<(egui::TextureHandle, figcraft_geom::Rect)> {
    let profile = doc.color_profile;
    let (img, actual) = frame_image(p, doc, bounds, scale, now, true)?;
    if let Some(image) = img {
        #[cfg(test)]
        p.uploaded.push((None, image.clone()));
        if let Some(t) = &mut p.anim_tex {
            t.set(image, egui::TextureOptions::LINEAR);
        } else {
            p.anim_tex = Some(ctx.load_texture("present-anim", image, egui::TextureOptions::LINEAR));
        }
    } else {
        let pix = p.anim_renderer.image()?;
        let patches = crate::render_worker::screen_patches(pix, p.anim_renderer.patched()?, profile)?;
        let texture = p.anim_tex.as_mut()?;
        for (pos, image) in patches {
            #[cfg(test)]
            {
                p.motion_patch_pixels += image.pixels.len();
            }
            texture.set_partial(pos, image, egui::TextureOptions::LINEAR);
        }
        #[cfg(test)]
        p.uploaded.push((None, crate::render_worker::screen_image(pix, profile)));
    }
    Some((p.anim_tex.clone()?, actual))
}

/// Reuse the static parts of a prototype instead of rasterising the entire screen every frame.
/// Animated image fills use the timed renderer; retained view rendering handles static artwork.
pub(super) fn frame_image(
    p: &mut Presenter,
    doc: figcraft_doc::Document,
    bounds: figcraft_geom::Rect,
    scale: f64,
    now: f64,
    motion: bool,
) -> Option<(Option<egui::ColorImage>, figcraft_geom::Rect)> {
    if !motion {
        p.anim_tex = None;
    }
    let id = p.current;
    if figcraft_render::images::animation_clock(&doc, id, now).is_some() {
        p.anim_renderer.clear();
        let pix = figcraft_render::render_area_at(&doc, &[id], bounds, scale, now)?;
        return Some((Some(crate::render_worker::screen_image(&pix, doc.color_profile)), bounds));
    }
    let page = doc.page_of(id)?;
    let profile = doc.color_profile;
    let (w, h) = figcraft_render::area_pixels(bounds, scale);
    let view = figcraft_render::View { origin: (bounds.x0, bounds.y0), scale, width: w as u32, height: h as u32 };
    let opts = figcraft_render::Options { background: Some(figcraft_color::Color::TRANSPARENT), solo: Some(id), ..Default::default() };
    let (view, _, work) = p.anim_renderer.render(&std::sync::Arc::new(doc), page, &view, &opts)?;
    #[cfg(test)]
    p.anim_work.push(work);
    #[cfg(not(test))]
    let _ = work;
    let pixels = p.anim_renderer.image()?;
    let partial = motion
        && p.anim_tex.as_ref().is_some_and(|t| t.size() == [pixels.width() as usize, pixels.height() as usize])
        && p.anim_renderer.patched().is_some();
    Some(((!partial).then(|| crate::render_worker::screen_image(pixels, profile)), view.page_rect()))
}

/// Milliseconds a smart-animate frame may take to build and render, so the transition plays at
/// close to the display's rate with room left for the rest of the frame.
pub(super) const ANIM_FRAME_MS: f64 = 12.0;

/// The lowest fraction of the device resolution a smart-animate frame is rendered at.
pub(super) const ANIM_DETAIL_MIN: f64 = 0.4;

/// The resolution (a fraction of the device's) for the next smart-animate frame, after one at
/// `detail` took `ms`: the rendered area follows the time, so the side scales with its square
/// root towards [`ANIM_FRAME_MS`], never past the device resolution nor below
/// [`ANIM_DETAIL_MIN`]. A frame with no usable time keeps `detail`.
///
/// Only the rasterising shrinks with the resolution: building the in-between screen (matching
/// and tweening the layers) costs the same at any size. When that work alone, or the work left at
/// the floor, is over the budget, the resolution stays at the floor and the frames come less
/// often than the display's rate; the motion still plays in real time, in fewer steps.
pub(super) fn next_anim_detail(detail: f64, ms: f64) -> f64 {
    let detail = if detail.is_finite() { detail.clamp(ANIM_DETAIL_MIN, 1.0) } else { 1.0 };
    if !ms.is_finite() || ms <= 0.0 {
        return detail;
    }
    (detail * (ANIM_FRAME_MS / ms).sqrt()).clamp(ANIM_DETAIL_MIN, 1.0)
}

/// How far `at` is from the nearest device pixel.
fn to_pixel(at: Pos2, ppp: f64) -> Vec2 {
    let ppp = ppp as f32;
    (at.to_vec2() * ppp).round() / ppp - at.to_vec2()
}

/// `r` at the size of texture `tex` when that holds one pixel per device pixel (its sides round
/// up), so drawn from a whole device pixel linear filtering copies its pixels instead of blending
/// neighbours, as the canvas does (#3049). Else `r` (a capped texture).
fn sized(r: Rect, tex: &egui::TextureHandle, ppp: f64) -> Rect {
    let size = tex.size_vec2() / ppp as f32;
    let over = (size - r.size()) * ppp as f32;
    if over.min_elem() > -1e-3 && over.max_elem() < 1.0 { Rect::from_min_size(r.min, size) } else { r }
}

/// The parts of `clip` outside `hole` (up to four disjoint rectangles; `clip` itself with no hole).
pub(super) fn base_parts(clip: Rect, hole: Option<Rect>) -> Vec<Rect> {
    let Some(h) = hole.filter(|h| h.is_positive()) else {
        return vec![clip];
    };
    let h = h.intersect(clip);
    if !h.is_positive() {
        return vec![clip];
    }
    [
        Rect::from_min_max(clip.min, egui::pos2(clip.max.x, h.min.y)),
        Rect::from_min_max(egui::pos2(clip.min.x, h.max.y), clip.max),
        Rect::from_min_max(egui::pos2(clip.min.x, h.min.y), egui::pos2(h.min.x, h.max.y)),
        Rect::from_min_max(egui::pos2(h.max.x, h.min.y), egui::pos2(clip.max.x, h.max.y)),
    ]
    .into_iter()
    .filter(|r| r.is_positive())
    .collect()
}

/// Whether two views of the page are the same up to the rounding of converting them back from the
/// screen.
fn same_view(a: figcraft_geom::Rect, b: figcraft_geom::Rect) -> bool {
    const EPS: f64 = 1e-3;
    (a.x0 - b.x0).abs() < EPS && (a.y0 - b.y0).abs() < EPS && (a.x1 - b.x1).abs() < EPS && (a.y1 - b.y1).abs() < EPS
}

#[derive(Clone, PartialEq)]
struct OverlayLayer {
    id: NodeId,
    by: (f64, f64),
    tint: Option<super::Color>,
    alpha: f32,
}

#[derive(Clone, PartialEq)]
pub(super) struct BackdropKey {
    screen: NodeId,
    rev: u64,
    fonts: u64,
    px: f64,
    layers: Vec<OverlayLayer>,
}

// An overlay's design position may be far away from its presented position.
// Sample the current screen and lower overlays where the player placed them.
fn overlay_texture(p: &mut Presenter, ctx: &egui::Context, l: &Layout, layers: &[OverlayLayer], px: f64) -> Option<super::FrameTex> {
    let top = layers.last()?;
    let doc = &l.disp;
    if doc.max_backdrop_radius() <= 0. {
        return None;
    }
    let fonts = figcraft_text::layout_generation();
    let key = BackdropKey { screen: p.current, rev: p.rev, fonts, px, layers: layers.to_vec() };
    if let Some((old, tex)) = &p.overlay_texture
        && old == &key
    {
        return Some(tex.clone());
    }
    if !doc
        .subtree(top.id)
        .iter()
        .any(|id| doc.node(*id).is_some_and(|n| n.visible && n.effects.iter().any(|e| e.visible && e.backdrop_radius() > 0.)))
    {
        return None;
    }
    let bounds = figcraft_render::export_bounds(doc, top.id)?;
    let scale = texture_scale(ctx, bounds, px);
    let mut scene = doc.clone();
    let page = scene.page_of(p.current)?;
    let mut roots = vec![p.current];
    for (i, layer) in layers.iter().enumerate() {
        if let Some(color) = layer.tint {
            let a = l.place.page(l.screen.min);
            let b = l.place.page(l.screen.max);
            let dim = scene.create(page, super::NodeKind::Rectangle, "Overlay", a.x, a.y, b.x - a.x, b.y - a.y).ok()?;
            scene.node_mut(dim)?.fills = vec![super::Paint::solid(color)];
            roots.push(dim);
        }
        if i + 1 < layers.len() {
            let world = scene.world_transform(layer.id);
            let parent = scene.node(layer.id)?.parent?;
            let local = scene.world_transform(parent).inverse() * super::Affine::translate(layer.by) * world;
            let n = scene.node_mut(layer.id)?;
            n.transform = local;
            n.opacity *= layer.alpha;
        }
        roots.push(layer.id);
    }
    let pix = figcraft_render::render_area_moved(&scene, &[top.id], &roots, bounds, scale, top.by)?;
    let img = crate::render_worker::screen_image(&pix, doc.color_profile);
    #[cfg(test)]
    p.uploaded.push((Some(top.id), img.clone()));
    let tex = ctx.load_texture("prototype-overlay", img, egui::TextureOptions::LINEAR);
    let ft = super::FrameTex { key: (p.rev, px.to_bits(), 0), tex, bounds, doc: None, fonts, used: p.texture_tick };
    p.overlay_texture = Some((key, ft.clone()));
    Some(ft)
}
