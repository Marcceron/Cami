//! Frosted menu surfaces. Only sample small, downscaled areas behind the chrome.
//! No GPU readback and no screenshot of the previous frame (which includes the menu).
use egui::{Color32, ColorImage, Context, Rect, Shape, TextureOptions, pos2, vec2};
use std::sync::{Arc, Weak};

/// Soft separation on matching canvas colours. Paint before the frosted face.
pub fn shadow(painter: &egui::Painter, rect: Rect, radius: u8, color: Color32) {
    let shadow = egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color };
    painter.add(shadow.as_shape(rect, egui::CornerRadius::same(radius)));
}

pub fn tint(base: Color32) -> Color32 {
    base.gamma_multiply(if base == Color32::WHITE { 0.82 } else { 0.76 })
}

// Radii in samples taken at approximately five points per pixel.
const MENU_RADIUS: usize = 2;
const SIDEBAR_RADIUS: usize = 8;

pub fn sidebar(base: Color32) -> Color32 {
    base.gamma_multiply(if base == Color32::WHITE { 0.86 } else { 0.84 })
}

#[derive(Clone)]
struct Canvas {
    pixels: Weak<ColorImage>,
    image: Rect,
    clip: Rect,
}

/// The canvas is registered during painting and consumed in the same viewport's output.
#[derive(Default)]
pub struct Glass(Option<Canvas>, Option<(Canvas, Color32)>);

pub fn backdrop(ctx: &Context, pixels: &Arc<ColorImage>, image: Rect, background: Color32) {
    ctx.plugin_or_default::<Glass>().lock().1 = Some((Canvas { pixels: Arc::downgrade(pixels), image, clip: image }, background));
}

#[derive(Clone)]
struct CachedPanel {
    source: Canvas,
    area: Rect,
    background: Color32,
    blurred: Arc<ColorImage>,
}

impl CachedPanel {
    fn matches(&self, source: &Canvas, area: Rect, background: Color32) -> bool {
        self.source.pixels.ptr_eq(&source.pixels) && self.source.image == source.image && self.area == area && self.background == background
    }
}

pub fn canvas(ctx: &Context, pixels: &Arc<ColorImage>, image: Rect, clip: Rect) {
    ctx.plugin_or_default::<Glass>().lock().0 = Some(Canvas { pixels: Arc::downgrade(pixels), image, clip });
}

impl egui::Plugin for Glass {
    fn debug_name(&self) -> &'static str {
        "Cami menu blur"
    }
    fn output_hook(&mut self, ctx: &Context, output: &mut egui::FullOutput) {
        let canvas = self.0.take();
        let extended = self.1.take();
        let backdrop = extended.as_ref().and_then(|(c, _)| c.pixels.upgrade().map(|im| (c, im)));
        let mut panel_index = 0;
        let source = canvas.as_ref().and_then(|c| c.pixels.upgrade().map(|im| (c, im)));
        let t = crate::theme::Tokens::get(ctx);
        let (panel, menu) = (tint(t.panel), tint(t.menu));
        let mut count = 0;
        let viewport = ctx.viewport_id();
        for i in 0..output.shapes.len() {
            let (behind, rest) = output.shapes.split_at_mut(i);
            // A frame with a shadow groups the shadow and its face. Leave the
            // shadow in place and frost only the face, before its children.
            let target = match &mut rest[0].shape {
                Shape::Vec(parts) => {
                    let Some(face) = parts.last_mut() else { continue };
                    face
                }
                face => face,
            };
            if let Shape::LineSegment { points, stroke } = target
                && stroke.color == t.sidebar_divider()
                && let Some((canvas, image)) = backdrop.as_ref()
                && !image.pixels.is_empty()
            {
                let bg = extended.as_ref().map_or(t.panel, |(_, bg)| *bg);
                *target = divider(*points, stroke.width, canvas, image, bg, &t);
                continue;
            }
            let Shape::Rect(r) = target else { continue };
            let side = r.fill == sidebar(t.panel);
            if (!side && r.fill != panel && r.fill != menu) || r.brush.is_some() || !r.rect.is_positive() || !r.rect.is_finite() {
                continue;
            }
            let area = r.rect;
            let size = [(area.width() / 5.).ceil().clamp(1., 384.) as usize, (area.height() / 5.).ceil().clamp(1., 384.) as usize];
            let [w, h] = size;
            let radius = if side { SIDEBAR_RADIUS } else { MENU_RADIUS };
            let pad = 2 * radius;
            let step = area.size() / vec2(w as f32, h as f32);
            let sample = area.expand2(step * pad as f32);
            let background = if side { extended.as_ref().map_or(t.panel, |(_, bg)| *bg) } else { t.panel };
            let input = if side { &backdrop } else { &source };
            // Keep one small sample per visible panel. Scrolling the layer tree
            // or changing fields doesn't change the backdrop.
            let cache = if side && panel_index < 6 {
                panel_index += 1;
                Some(egui::Id::unique(("cami_panel", viewport, panel_index)))
            } else {
                None
            };
            let cached = cache
                .and_then(|id| ctx.data(|d| d.get_temp::<CachedPanel>(id)))
                .filter(|old| input.as_ref().is_some_and(|(c, _)| old.matches(c, area, background)));
            let low = if let Some(old) = cached {
                old.blurred
            } else {
                let mut low = ColorImage::filled([w + 2 * pad, h + 2 * pad], background);
                if let Some((c, img)) = input {
                    let clip = c.image.intersect(c.clip);
                    if clip.intersects(sample) && !img.pixels.is_empty() {
                        for y in 0..low.height() {
                            for x in 0..low.width() {
                                let p = sample.min + step * vec2(x as f32 + 0.5, y as f32 + 0.5);
                                if clip.contains(p) {
                                    let uv = (p - c.image.min) / c.image.size();
                                    low[(x, y)] = img[(
                                        ((uv.x * img.width() as f32) as usize).min(img.width() - 1),
                                        ((uv.y * img.height() as f32) as usize).min(img.height() - 1),
                                    )];
                                }
                            }
                        }
                    }
                }
                // Include surrounding inspector fields and labels in dropdown backdrops.
                if !side && (r.fill == menu || h > 12) {
                    let start = behind
                        .iter()
                        .rposition(|s| matches!(&s.shape, Shape::Mesh(m) if m.vertices.len()==4 && m.calc_bounds().intersects(area)))
                        .map_or(0, |i| i + 1);
                    for s in &behind[start..] {
                        let (bounds, color) = match &s.shape {
                            Shape::Rect(b) if b.fill.a() == 255 && b.brush.is_none() => (b.rect, b.fill),
                            Shape::Text(b) => (b.visual_bounding_rect(), t.text.gamma_multiply(0.16)),
                            _ => continue,
                        };
                        let visible = bounds.intersect(sample).intersect(s.clip_rect);
                        if !visible.is_positive() {
                            continue;
                        }
                        let a = (visible.min - sample.min) / step;
                        let b = (visible.max - sample.min) / step;
                        for y in a.y as usize..(b.y.round() as usize).min(low.height()) {
                            for x in a.x as usize..(b.x.round() as usize).min(low.width()) {
                                low[(x, y)] = low[(x, y)].blend(color);
                            }
                        }
                    }
                }
                blur(&mut low, radius);
                let blurred = Arc::new(low);
                if let (Some(id), Some((c, _))) = (cache, input) {
                    ctx.data_mut(|d| d.insert_temp(id, CachedPanel { source: (*c).clone(), area, background, blurred: Arc::clone(&blurred) }));
                }
                blurred
            };
            let texture =
                ctx.load_texture_cached("Cami frosted glass", egui::Id::unique(("cami_glass", viewport, count)), low, TextureOptions::LINEAR);
            count += 1;
            let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            let inset = vec2(pad as f32 / (w + 2 * pad) as f32, pad as f32 / (h + 2 * pad) as f32);
            let back = egui::epaint::RectShape::filled(area, r.corner_radius, Color32::WHITE).with_texture(texture.id(), uv.shrink2(inset));
            *target = Shape::Vec(vec![Shape::Rect(back), Shape::Rect(r.clone())]);
        }
        // The normal texture flush precedes output hooks.
        if count > 0 {
            output.textures_delta.append(ctx.tex_manager().write().take_delta());
        }
    }
}

// The outer edge needs less ink wherever the canvas itself separates the
// panel. Inside the panel keep a smaller, consistent change in brightness.
fn divider_color(t: &crate::theme::Tokens, behind: Color32, edge: bool) -> Color32 {
    let lightness = |c: Color32| 0.213 * c.r() as f32 + 0.715 * c.g() as f32 + 0.072 * c.b() as f32;
    let panel = lightness(behind.blend(sidebar(t.panel)));
    let range = if t.dark { 255. - panel } else { panel };
    let delta = if edge {
        let separation = (panel - lightness(behind)).abs();
        5. + 30. / (1. + (separation / 48.).powi(2))
    } else {
        29.
    };
    let alpha = (delta * 255. / range.max(1.)).round() as u8;
    if t.dark { Color32::from_white_alpha(alpha) } else { Color32::from_black_alpha(alpha) }
}

// Interpolate along the line using the existing canvas preview. A small
// neighbourhood avoids abrupt changes on individual letters and grid lines.
fn divider([a, b]: [egui::Pos2; 2], width: f32, canvas: &Canvas, image: &ColorImage, bg: Color32, t: &crate::theme::Tokens) -> Shape {
    let edge = a.x == b.x;
    let half = if edge { vec2(width * 0.5, 0.) } else { vec2(0., width * 0.5) };
    let steps = ((b - a).length() / 16.).ceil().clamp(1., 512.) as u32;
    let mut mesh = egui::Mesh::default();
    for i in 0..=steps {
        let p = a.lerp(b, i as f32 / steps as f32);
        let mut sum = [0u16; 3];
        for offset in [vec2(0., 0.), vec2(-6., 0.), vec2(6., 0.), vec2(0., -6.), vec2(0., 6.)] {
            let at = p + offset;
            let c = if canvas.image.contains(at) && canvas.image.is_positive() {
                let uv = (at - canvas.image.min) / canvas.image.size();
                image.pixels[((uv.x * image.width() as f32) as usize).min(image.width() - 1)
                    + ((uv.y * image.height() as f32) as usize).min(image.height() - 1) * image.width()]
            } else {
                bg
            };
            for (s, channel) in sum.iter_mut().zip([c.r(), c.g(), c.b()]) {
                *s += u16::from(channel);
            }
        }
        let [r, g, b] = sum.map(|v| (v / 5) as u8);
        let color = divider_color(t, Color32::from_rgb(r, g, b), edge);
        mesh.colored_vertex(p - half, color);
        mesh.colored_vertex(p + half, color);
        if i > 0 {
            let k = 2 * i;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    Shape::mesh(mesh)
}

#[test]
fn edges_fade_when_canvas_and_panel_already_contrast() {
    use crate::theme::Tokens;
    for (t, opposite) in [(Tokens::dark(), Color32::WHITE), (Tokens::light(), Color32::BLACK)] {
        let similar = divider_color(&t, t.panel, true);
        let different = divider_color(&t, opposite, true);
        assert!(different.a() > 0 && different.a() < similar.a());
        for bg in [Color32::BLACK, Color32::GRAY, Color32::WHITE] {
            let panel = bg.blend(sidebar(t.panel));
            let line = panel.blend(divider_color(&t, bg, false));
            assert!((26..=32).contains(&line.r().abs_diff(panel.r())));
        }
    }
}

// Two separable box passes approximate a Gaussian. The extra samples around
// the target keep colours continuous right up to the rounded edges.
fn blur(img: &mut ColorImage, radius: usize) {
    let [w, h] = img.size;
    let width = radius * 2 + 1;
    debug_assert!(w >= width && h >= width);
    let mut buffer = img.pixels.clone();
    // Slide the sum along each scanline so a wider radius still costs two
    // pixel reads per step. Only the padded, unshown edges are left untouched.
    for (lines, len, stride, line_step) in [(h, w, 1, w), (w, h, w, 1)].into_iter().cycle().take(4) {
        for line in 0..lines {
            let start = line * line_step;
            let mut sum = [0u16; 3];
            for j in 0..len {
                let i = start + j * stride;
                let incoming = img.pixels[i];
                sum[0] += u16::from(incoming.r());
                sum[1] += u16::from(incoming.g());
                sum[2] += u16::from(incoming.b());
                if j + 1 < width {
                    continue;
                }
                let [r, g, b] = sum.map(|s| (s / width as u16) as u8);
                buffer[i - radius * stride] = Color32::from_rgb(r, g, b);
                let outgoing = img.pixels[i - 2 * radius * stride];
                sum[0] -= u16::from(outgoing.r());
                sum[1] -= u16::from(outgoing.g());
                sum[2] -= u16::from(outgoing.b());
            }
        }
        std::mem::swap(&mut img.pixels, &mut buffer);
    }
}

#[test]
fn sidebars_diffuse_edges_farther_than_menus() {
    let mut panel = ColorImage::filled([96, 48], Color32::BLACK);
    for y in 0..48 {
        for x in 48..96 {
            panel[(x, y)] = Color32::WHITE;
        }
    }
    let mut menu = panel.clone();
    blur(&mut menu, MENU_RADIUS);
    blur(&mut panel, SIDEBAR_RADIUS);
    assert_eq!(menu[(41, 24)], Color32::BLACK);
    assert!(panel[(41, 24)].r() > 0 && panel[(54, 24)].r() < 255);
    assert_eq!(panel[(72, 24)], Color32::WHITE);
}

#[test]
fn glass_softens_edges_without_changing_a_uniform_surface() {
    let mut im = ColorImage::filled([28, 20], Color32::WHITE);
    for y in 0..20 {
        for x in 0..14 {
            im[(x, y)] = Color32::BLACK;
        }
    }
    blur(&mut im, MENU_RADIUS);
    assert_eq!(im[(5, 10)], Color32::BLACK);
    assert_eq!(im[(22, 10)], Color32::WHITE);
    assert!(im[(13, 10)].r() > 0 && im[(14, 10)].r() < 255);
}

#[test]
fn menu_shadow_and_controls_stay_outside_the_blurred_face() {
    let ctx = Context::default();
    ctx.add_plugin(Glass::default());
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let t = crate::theme::Tokens::get(ui.ctx());
        egui::Frame::NONE.fill(tint(t.menu)).corner_radius(10).shadow(egui::Shadow { blur: 10, color: Color32::BLACK, ..Default::default() }).show(
            ui,
            |ui| {
                ui.label("Foreground");
            },
        );
    });
    // This test has no renderer to consume texture uploads.
    output.textures_delta.clear();
    assert!(output.shapes.iter().any(|s| {
        let Shape::Vec(parts) = &s.shape else { return false };
        let [Shape::Rect(_shadow), Shape::Vec(faces)] = parts.as_slice() else { return false };
        matches!(faces.first(), Some(Shape::Rect(b)) if b.brush.is_some())
    }));
    assert!(output.shapes.iter().any(|s| matches!(s.shape, Shape::Text(_))));
}
