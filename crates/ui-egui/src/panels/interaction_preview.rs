//! A lightweight motion sample: direction, timing and easing without rendering the user's file.

use egui::{Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use figcraft_doc::proto::{Interaction, Transition};

fn sample(painter: &egui::Painter, screen: Rect, ink: Color32, accent: Color32, background: Color32, alpha: f32, progress: f32) {
    painter.rect_filled(screen, 0, background.gamma_multiply(alpha));
    let ink = ink.gamma_multiply(alpha);
    let accent = accent.gamma_multiply(alpha);
    let width = screen.width();
    let height = screen.height();
    let x = screen.left() + width * 0.12;
    // The same three pieces, changing position and size: the easing's overshoot remains visible.
    for row in 0..3 {
        let y = screen.top() + height * (0.15 + row as f32 * 0.25);
        let w = width * (0.76 - 0.20 * progress * (row as f32 / 2.0));
        let h = height * (0.12 + 0.08 * progress * (row as f32 / 2.0));
        let rect = Rect::from_min_size(pos2(x, y), vec2(w.max(1.0), h.max(1.0)));
        painter.rect_stroke(rect, 1, Stroke::new(1.0, ink), StrokeKind::Inside);
    }
    let selected = Rect::from_min_size(pos2(x, screen.top() + height * (0.15 + 0.50 * progress)), vec2(width * 0.76, height * 0.12));
    painter.rect_filled(selected, 1, accent);
}

pub(super) fn show(ui: &mut Ui, it: &Interaction, phase: f64) {
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), egui::Sense::hover());
    crate::a11y::image(&response, crate::i18n::tr("Preview"));
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.painter().rect_filled(area, 5, t.field);
    let screen = Rect::from_center_size(area.center(), vec2(64.0, 80.0));
    ui.painter().rect_stroke(screen.expand(3.0), 2, Stroke::new(1.0, t.text_secondary), StrokeKind::Inside);
    let painter = ui.painter().with_clip_rect(screen);
    let progress = it.easing.eval(phase) as f32;
    if matches!(it.transition, Transition::SmartAnimate) {
        sample(&painter, screen, t.text_secondary, t.accent, t.field, 1.0, progress);
    } else {
        let placement = crate::present::transition_frames(it.transition, progress);
        let shifted = |offset: (f32, f32)| screen.translate(vec2(screen.width() * offset.0, screen.height() * offset.1));
        let source = || sample(&painter, shifted(placement.from_off), t.text_secondary, t.accent, t.field, placement.from_alpha, 0.0);
        let target = || sample(&painter, shifted(placement.to_off), t.text_secondary, t.accent, t.field, placement.to_alpha, 1.0);
        if placement.from_on_top {
            target();
            source();
        } else {
            source();
            target();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::Shape;
    use figcraft_doc::proto::{Direction, Easing};
    use serde_json::json;

    fn interaction(transition: Transition, easing: Easing) -> Interaction {
        serde_json::from_value(json!({"actions": [], "transition": transition, "easing": easing})).unwrap()
    }

    fn marker(ctx: &egui::Context, it: &Interaction, phase: f64) -> Rect {
        let mut output = ctx
            .run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(280.0, 180.0))), ..Default::default() }, |ui| {
                show(ui, it, phase)
            });
        let accent = crate::theme::Tokens::get(ctx).accent;
        let result = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(rect) if rect.fill == accent => Some(rect.rect),
                _ => None,
            })
            .next_back()
            .expect("a moving sample marker");
        assert!(
            !ctx.tex_manager().read().allocated().any(|(_, meta)| meta.name == "interaction-preview"),
            "motion samples do not rasterize the document"
        );
        output.textures_delta.clear();
        result
    }

    #[test]
    fn sample_moves_continuously_and_uses_the_chosen_easing() {
        let ctx = crate::framework::headless_context();
        let it = interaction(Transition::SmartAnimate, Easing::Linear);
        let start = marker(&ctx, &it, 0.0);
        let a = marker(&ctx, &it, 0.201);
        let b = marker(&ctx, &it, 0.209);
        let end = marker(&ctx, &it, 1.0);
        assert!(start.center().y < a.center().y && a.center().y < b.center().y && b.center().y < end.center().y);
        let linear = marker(&ctx, &it, 0.5).center().y;
        assert!(marker(&ctx, &interaction(Transition::SmartAnimate, Easing::EaseIn), 0.5).center().y < linear);
        assert!(marker(&ctx, &interaction(Transition::SmartAnimate, Easing::EaseOut), 0.5).center().y > linear);
    }

    #[test]
    fn sample_moves_in_each_selected_direction() {
        let ctx = crate::framework::headless_context();
        for direction in [Direction::Left, Direction::Right, Direction::Top, Direction::Bottom] {
            let it = interaction(Transition::MoveIn { direction }, Easing::Linear);
            let a = marker(&ctx, &it, 0.25).center();
            let b = marker(&ctx, &it, 0.75).center();
            match direction {
                Direction::Left => assert!(a.x > b.x),
                Direction::Right => assert!(a.x < b.x),
                Direction::Top => assert!(a.y > b.y),
                Direction::Bottom => assert!(a.y < b.y),
            }
        }
    }
}
