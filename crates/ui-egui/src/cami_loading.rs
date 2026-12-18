//! The native loader shares the editor's frame clock and never captures pointer input.
use crate::{FigApp, i18n::tr, theme::Tokens};
use egui::{Color32, Context, Pos2, Rect, Stroke, emath::Rot2, pos2, vec2};
use figcraft_engine::{cmd::file::PreparedOpen, file_access};
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Loading {
    since: Option<f64>,
    queue: VecDeque<String>,
    active: Option<(String, Receiver<PreparedOpen>)>,
}

pub(super) fn queue(app: &mut FigApp, params: &serde_json::Value) -> bool {
    let Some(path) = params["path"].as_str() else { return false };
    if params.as_object().is_none_or(|obj| obj.len() != 1)
        || file_access::current().is_some()
        || app.automation_roots.is_some()
        || !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() >= 1_048_576)
        || app.session.docs.iter().any(|d| d.path.as_deref() == Some(path))
    {
        return false;
    }
    let loading = &mut app.loading;
    if !loading.queue.iter().any(|p| p == path) && !loading.active.as_ref().is_some_and(|(p, _)| p == path) {
        loading.queue.push_back(path.into());
    }
    if let Some(ctx) = &app.ui_context {
        ctx.request_repaint();
    }
    true
}

pub(super) fn poll(app: &mut FigApp, ctx: &Context) {
    if let Some((path, rx)) = app.loading.active.take() {
        match rx.try_recv() {
            Ok(prepared) => {
                prepared.stage(&mut app.session);
                let result = app.run_user("file.open", serde_json::json!({"path":path}));
                PreparedOpen::clear(&mut app.session);
                if result.is_some() {
                    app.ui.home = false;
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                app.loading.active = Some((path, rx));
                return;
            }
            Err(_) => app.show_error(tr("File loading stopped unexpectedly.").to_string()),
        }
    }
    if let Some(path) = app.loading.queue.pop_front() {
        let (tx, rx) = mpsc::channel();
        let file = path.clone();
        let repaint = ctx.clone();
        match std::thread::Builder::new().name("cami-open".into()).spawn(move || {
            let _ = tx.send(PreparedOpen::read(file));
            repaint.request_repaint();
        }) {
            Ok(_) => app.loading.active = Some((path, rx)),
            Err(e) => {
                app.show_error(e.to_string());
                ctx.request_repaint();
            }
        }
    }
}

fn delay(start: &mut Option<f64>, busy: bool, now: f64) -> Option<f64> {
    if !busy {
        *start = None;
        return None;
    }
    Some(now - *start.get_or_insert(now) - 1.5)
}

pub(super) fn show(app: &mut FigApp, ctx: &Context) {
    let busy = app.loading.active.is_some() || app.async_control.has_in_flight() || app.ui.code_project.working();
    let Some(elapsed) = delay(&mut app.loading.since, busy, ctx.input(|i| i.time)) else { return };
    if elapsed < 0. {
        ctx.request_repaint_after(Duration::from_secs_f64(-elapsed));
        return;
    }
    let still = app.reduce_motion();
    let time = if still { 0.6 } else { elapsed as f32 };
    if !still {
        ctx.request_repaint_after(Duration::from_millis(20));
    }
    let t = Tokens::get(ctx);
    let opening = app.loading.active.is_some();
    let label = if opening {
        tr("Opening the file…")
    } else if app.async_control.has_in_flight() {
        tr("Saving…")
    } else {
        tr("Working…")
    };
    let anchor = if opening { egui::Align2::CENTER_CENTER } else { egui::Align2::RIGHT_BOTTOM };
    let offset = if opening { vec2(0., 0.) } else { vec2(-16., -52.) };
    let width = (ctx.content_rect().width() - 40.).clamp(120., if opening { 340. } else { 220. });
    egui::Area::new(egui::Id::unique("cami_wait")).order(egui::Order::Foreground).anchor(anchor, offset).interactable(false).show(ctx, |ui| {
        egui::Frame::new().fill(t.panel).stroke(Stroke::new(1., t.border)).corner_radius(16).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(width, width * 0.48), egui::Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
            paint(ui, rect, time, still);
        });
    });
}

fn ease(v: f32) -> f32 {
    let x = v.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn paint(ui: &egui::Ui, rect: Rect, time: f32, still: bool) {
    use std::f32::consts::{PI, TAU};
    let ctx = ui.ctx();
    let key = egui::Id::unique("cami_loading_atlas");
    let texture = if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        tex
    } else {
        let Ok(img) = image::load_from_memory(include_bytes!("../../../cami/artwork/Loading.png")) else { return };
        let rgba = img.to_rgba8();
        let tex = ctx.load_texture(
            "cami-loading",
            egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba),
            egui::TextureOptions::LINEAR,
        );
        ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
        tex
    };
    let p = ui.painter();
    let s = rect.width() / 600.;
    let at = |x, y| rect.min + vec2(x - 20., y - 14.) * s;
    let sprite = |[x, y, w, h]: [f32; 4], top: Pos2, scale: f32, pivot: Pos2, angle: f32, color: Color32| {
        let mut mesh = egui::Mesh::with_texture(texture.id());
        mesh.add_rect_with_uv(
            Rect::from_min_size(top, vec2(w, h) * s * scale),
            Rect::from_min_size(pos2(x / 350., y / 350.), vec2(w, h) / 350.),
            color,
        );
        let rot = Rot2::from_angle(angle);
        for v in &mut mesh.vertices {
            v.pos = pivot + rot * (v.pos - pivot);
        }
        p.add(mesh);
    };
    let dark = ui.visuals().dark_mode;
    let green = if dark { Color32::from_rgb(0, 255, 143) } else { Color32::from_rgb(21, 24, 25) };
    let theme = Tokens::get(ctx);
    let t = (time % 2.) / 2.;
    let k = (time / 2.) as usize % 4;
    let pulse = |a: f32, b: f32| (PI * ((t - a) / b).clamp(0., 1.)).sin();
    let open = ease((t - 0.35) / 0.12) * (1. - ease((t - 0.68) / 0.1));
    let flex = 1.6 * pulse(0.46, 0.36);
    let x = 165. - 4. * pulse(0.3, 0.16) + 7. * pulse(0.46, 0.22);
    let y = 66. + 1.5 * (TAU * t).sin() + flex + 4. * pulse(0.73, 0.18);
    sprite([0., 0., 350., 140.], at(60., 80. + flex), 1., at(170., 160.), 0.008 * (TAU * t).sin(), Color32::WHITE);
    let stroke = |a, b, w, c| {
        p.line_segment([a, b], Stroke::new(w * s, c));
    };
    for (dx, foot, h) in [(41., 201., 154.), (64., 235., 156.)] {
        let knee = at(x + dx - 6., 140. + flex);
        stroke(at(x + dx, y + 57.), knee, 10., green);
        stroke(knee, at(foot, h + flex), 10., green);
        for i in [0., 6.] {
            stroke(at(foot, h - 2. + flex), at(foot + i, h + 5. + flex), 5., green);
        }
    }
    let base = at(x, y);
    let hinge = at(x + 65., y + 61.);
    sprite([0., 150., 125., 194.], base, 0.65, base, 0., green);
    sprite([244., 236., 85., 24.], at(x + 94. * 0.65, y + 86. * 0.65), 0.65, hinge, open * 0.30, green);
    let angle = -open * 0.16;
    sprite([145., 150., 94., 100.], at(x + 95. * 0.65, y), 0.65, hinge, angle, green);
    let eye = hinge + Rot2::from_angle(angle) * (at(x + 92.6, y + 42.3) - hinge);
    let blink = 1. - 0.96 * pulse(0.765, 0.085);
    p.add(egui::epaint::EllipseShape::filled(eye, vec2(9.3, 9.3 * blink) * s, theme.panel));
    let a = TAU * t.min(0.55);
    let fly = at(463. + 42. * (a * 1.55).sin() + 10. * (a * 4.).sin(), 103. + [24., -24., 17., -19.][k] * (a * 2.5).sin() + 5. * (a * 5.).sin());
    if blink > 0.5 {
        p.circle_filled(eye + vec2(3.5 * s, (fly.y - eye.y) * 0.08), 2.6 * s, green);
    }
    let back = ease((t - 0.575) / 0.14);
    let mouth = at(x + 83., y + 64.);
    let reach = (1. - (1. - ((t - 0.46) / 0.09).clamp(0., 1.)).powi(3)) * (1. - back);
    let tip = mouth.lerp(fly, reach);
    if reach > 0.02 {
        let pink = Color32::from_rgb(255, 117, 151);
        stroke(mouth, tip, 7., pink);
        p.circle_filled(tip, 6. * s, pink);
    }
    let scale = ease(t / 0.12) * (1. - ease((back - 0.62) / 0.38));
    let bug = fly.lerp(mouth, back);
    let rgb = if dark {
        [[195, 164, 255], [255, 218, 100], [117, 202, 255], [255, 144, 117]]
    } else {
        [[107, 74, 202], [172, 98, 0], [0, 111, 178], [194, 48, 86]]
    };
    let [r, g, b] = rgb[k];
    let color = Color32::from_rgb(r, g, b);
    if scale > 0.01 {
        if t < 0.55 {
            for sign in [-1., 1.] {
                let center = bug + vec2(sign * 16., -24.) * s * scale;
                p.add(egui::epaint::EllipseShape::stroke(
                    center,
                    vec2(10., 4. + 3. * (TAU * time * 8.).sin()) * s * scale,
                    Stroke::new(2. * s, theme.text_secondary),
                ));
            }
        }
        sprite([151. + 50. * k as f32, 276., 48., 48.], bug - vec2(24., 24.) * s * scale, scale, bug, 0.21 * (a * 3.).sin() + back * 1.75, color);
    }
    let hit = pulse(0.54, 0.1);
    if hit > 0.01 {
        for i in 0..6 {
            let d = egui::Vec2::angled(i as f32 * TAU / 6.) * s;
            stroke(fly + d * 27., fly + d * (27. + hit * 12.), 3., color);
        }
    }
    // No byte count is available: a travelling segment never implies a completion percentage.
    let bar = Rect::from_min_size(at(160., 247.), vec2(320., 8.) * s);
    p.rect_filled(bar, 5., theme.border_strong);
    let pos = if still { 0.5 } else { 0.5 - 0.5 * (TAU * t).cos() };
    p.rect_filled(
        Rect::from_min_size(bar.min + vec2(220. * s * pos, 0.), vec2(100., 8.) * s),
        5.,
        if dark { green } else { Color32::from_rgb(0, 144, 89) },
    );
}

#[test]
fn quick_jobs_never_show_and_completion_resets_timer() {
    let mut start = None;
    assert!(delay(&mut start, true, 1.).unwrap() < 0.);
    assert!(delay(&mut start, false, 2.).is_none());
    assert!(delay(&mut start, true, 3.).unwrap() < 0.);
    assert!(delay(&mut start, true, 5.).unwrap() > 0.);
    assert!(delay(&mut start, false, 5.).is_none());
}

#[test]
fn activity_draws_only_while_waiting_and_reuses_the_texture() {
    use crate::layers_drag_tests::Ui;
    let mut u = Ui::new(figcraft_engine::Session::empty());
    let (tx, rx) = mpsc::channel();
    u.app.loading.active = Some(("demo".into(), rx));
    let meshes =
        |u: &mut Ui| crate::live_tests::flat(&u.frame_output(vec![]).shapes).into_iter().filter(|x| matches!(x, egui::Shape::Mesh(_))).count();
    let idle = meshes(&mut u);
    u.app.loading.since = Some(-2.);
    u.frame(vec![]);
    let active = meshes(&mut u);
    assert!(active >= idle + 4);
    u.app.session.prefs.reduce_motion = true;
    assert!(meshes(&mut u) >= idle + 4);
    u.app.loading.active = None;
    assert!(meshes(&mut u) < active);
    drop(tx);
}

#[test]
fn queued_path_opens_once_in_background() {
    let mut u = crate::layers_drag_tests::Ui::new(figcraft_engine::Session::empty());
    let path = std::env::temp_dir().join(format!("cami-loading-{}.svg", std::process::id()));
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'><rect width='10' height='10'/><!--{}--></svg>",
        " ".repeat(1_048_576)
    );
    std::fs::write(&path, svg).unwrap();
    let params = serde_json::json!({"path":path});
    assert!(queue(&mut u.app, &params));
    assert!(queue(&mut u.app, &params));
    assert_eq!(u.app.loading.queue.len(), 1);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        poll(&mut u.app, &u.ctx);
        if u.app.loading.active.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_file(path).unwrap();
    assert_eq!(u.app.session.docs.len(), 1);
    assert!(!u.app.ui.home);
}
