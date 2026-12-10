//! Component browser shared by instance swaps and component properties. Slash-separated names
//! form folders; searching matches the full name across folders. Previews use the Assets renderer.

use std::collections::BTreeMap;

use egui::{Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use figcraft_doc::{Document, NodeId, NodeKind};

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;

pub(super) type CompGroups<'a> = Vec<(Option<&'a str>, Vec<(NodeId, &'a str)>)>;

#[derive(Clone, Default)]
struct Browser {
    query: String,
    folder: Option<(Option<String>, String)>,
    highlighted: Option<usize>,
}

#[derive(Clone)]
enum Target {
    Folder(Option<String>, String),
    Component(NodeId),
}

struct Entry {
    label: String,
    full_name: String,
    target: Target,
}

type Groups = Vec<(Option<String>, Vec<Entry>)>;

struct Found {
    groups: Groups,
    highlighted: Option<usize>,
    moved: bool,
    entered: Option<Target>,
}

fn parent(browser: &mut Browser) {
    browser.folder = browser.folder.take().and_then(|(group, path)| path.rsplit_once('/').map(|(p, _)| (group, p.to_owned())));
    browser.highlighted = None;
}

fn entries(groups: CompGroups<'_>, browser: &Browser) -> Groups {
    let query = browser.query.trim().to_lowercase();
    let searching = !query.is_empty();
    groups
        .into_iter()
        .filter_map(|(heading, components)| {
            let heading = heading.map(str::to_owned);
            let prefix = if searching {
                String::new()
            } else if let Some((group, path)) = &browser.folder {
                if group != &heading {
                    return None;
                }
                format!("{path}/")
            } else {
                String::new()
            };
            let mut folders = BTreeMap::new();
            let mut rows = Vec::new();
            for (id, name) in components {
                if searching {
                    if name.to_lowercase().contains(&query) {
                        rows.push(Entry { label: name.to_owned(), full_name: name.to_owned(), target: Target::Component(id) });
                    }
                    continue;
                }
                let Some(relative) = name.strip_prefix(&prefix) else { continue };
                if let Some((folder, _)) = relative.split_once('/')
                    && !folder.is_empty()
                {
                    folders.entry(folder.to_owned()).or_insert_with(|| format!("{prefix}{folder}"));
                    continue;
                }
                rows.push(Entry { label: relative.to_owned(), full_name: name.to_owned(), target: Target::Component(id) });
            }
            let mut all: Vec<_> = folders
                .into_iter()
                .map(|(label, path)| Entry { label, full_name: path.clone(), target: Target::Folder(heading.clone(), path) })
                .collect();
            all.extend(rows);
            (!all.is_empty()).then_some((heading, all))
        })
        .collect()
}

pub(super) fn component_menu<'a>(
    ui: &Ui,
    doc: &Document,
    field: &Response,
    width: f32,
    groups: impl FnOnce() -> CompGroups<'a>,
    checked: impl Fn(NodeId) -> bool,
) -> Option<NodeId> {
    component_picker(ui, doc, field, width, groups, checked, false)
}

pub(super) fn preferred_menu<'a>(
    ui: &Ui,
    doc: &Document,
    field: &Response,
    width: f32,
    groups: impl FnOnce() -> CompGroups<'a>,
    checked: impl Fn(NodeId) -> bool,
) -> Option<NodeId> {
    component_picker(ui, doc, field, width, groups, checked, true)
}

fn component_picker<'a>(
    ui: &Ui,
    doc: &Document,
    field: &Response,
    width: f32,
    groups: impl FnOnce() -> CompGroups<'a>,
    checked: impl Fn(NodeId) -> bool,
    multiple: bool,
) -> Option<NodeId> {
    let opened = field.clicked();
    let key = field.id.with("component_browser");
    if opened {
        ui.data_mut(|d| {
            d.insert_temp(key, Browser::default());
            d.remove::<Previews>(key.with("previews"));
        });
    }
    crate::combo_menu::Menu::new(ui, field)
        .height(440.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .style(crate::right::menu_style)
        .show_ui_with_header(
            |ui| search(ui, key, width.max(280.0), opened, groups(), multiple),
            |ui, found| rows(ui, doc, key, &found, &checked, multiple),
        )
        .flatten()
}

fn search(ui: &mut Ui, key: Id, width: f32, opened: bool, groups: CompGroups<'_>, multiple: bool) -> Found {
    ui.set_min_width(width);
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(tr(if multiple { "Preferred components" } else { "Swap instance" })).font(semibold(12.0)).color(t.text));
    let mut browser: Browser = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    let before = browser.query.clone();
    let (step, enter) = ui.input_mut(|i| {
        if (!browser.query.is_empty() || browser.folder.is_some()) && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
            if browser.query.is_empty() {
                parent(&mut browser);
            } else {
                browser.query.clear();
            }
        }
        let down = i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) as i64;
        (down - i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) as i64, i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    });
    let query_id = key.with("query");
    if opened || ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_)))) {
        ui.memory_mut(|m| m.request_focus(query_id));
    }
    let response = ui.add(
        egui::TextEdit::singleline(&mut browser.query)
            .id(query_id)
            .event_filter(egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: true })
            .hint_text(tr("Search"))
            .desired_width(ui.available_width())
            .font(regular(11.5)),
    );
    widgets::select_all_on_focus(ui, &response, &browser.query);
    if let Some((_, path)) = &browser.folder {
        let label = format!("‹ {path}");
        if ui.add_sized([ui.available_width(), 28.0], egui::Button::new(label).frame(false)).on_hover_text(tr("Back")).clicked() {
            parent(&mut browser);
        }
    }
    let groups = entries(groups, &browser);
    let count = groups.iter().map(|(_, cs)| cs.len()).sum::<usize>();
    if browser.query != before || count == 0 {
        browser.highlighted = None;
    }
    let moved = step != 0 && count > 0;
    if moved {
        let at = browser.highlighted.map_or(if step > 0 { -1 } else { count as i64 }, |n| n as i64) + step;
        browser.highlighted = usize::try_from(at.clamp(0, count as i64 - 1)).ok();
    }
    let entered = enter.then(|| groups.iter().flat_map(|(_, cs)| cs).nth(browser.highlighted.unwrap_or(0)).map(|e| e.target.clone())).flatten();
    let highlighted = browser.highlighted;
    ui.data_mut(|d| d.insert_temp(key, browser));
    Found { groups, highlighted, moved, entered }
}

#[derive(Clone, Default)]
struct Previews {
    textures: BTreeMap<NodeId, Option<egui::TextureHandle>>,
    scale: f32,
}

fn rows(ui: &mut Ui, doc: &Document, key: Id, found: &Found, checked: &impl Fn(NodeId) -> bool, multiple: bool) -> Option<NodeId> {
    if found.groups.is_empty() {
        widgets::label(ui, tr("No matching components"), Tokens::get(ui.ctx()).text_secondary);
        return None;
    }
    let mut action = found.entered.clone();
    let cache_key = key.with("previews");
    let mut previews: Previews = ui.data(|d| d.get_temp(cache_key)).unwrap_or_default();
    let scale = ui.ctx().pixels_per_point();
    if previews.scale != scale {
        previews.textures.clear();
        previews.scale = scale;
    }
    let mut rendered = 0;
    let mut index = 0;
    for (heading, entries) in &found.groups {
        if let Some(heading) = heading {
            ui.label(egui::RichText::new(heading).font(semibold(11.0)).color(Tokens::get(ui.ctx()).text_secondary));
        }
        for entry in entries {
            let selected = matches!(entry.target, Target::Component(c) if checked(c));
            let lit = found.highlighted == Some(index);
            index += 1;
            let response = ui.push_id((&entry.full_name, index), |ui| preview_row(ui, doc, entry, selected, lit, &mut previews, &mut rendered)).inner;
            if lit && found.moved {
                response.request_focus();
                response.scroll_to_me(None);
            }
            if response.clicked() {
                action = Some(entry.target.clone());
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(cache_key, previews));
    match action {
        Some(Target::Component(c)) => {
            if multiple {
                // Keep typing/filtering after a check, and let the search own Escape before the
                // parent property editor or canvas handles it.
                ui.memory_mut(|m| m.request_focus(key.with("query")));
            } else {
                ui.close();
            }
            Some(c)
        }
        Some(Target::Folder(group, path)) => {
            let mut browser: Browser = ui.data(|d| d.get_temp(key)).unwrap_or_default();
            browser.folder = Some((group, path));
            browser.highlighted = None;
            ui.data_mut(|d| d.insert_temp(key, browser));
            ui.memory_mut(|m| m.request_focus(key.with("query")));
            ui.ctx().request_repaint();
            None
        }
        None => None,
    }
}

fn preview_row(ui: &mut Ui, doc: &Document, entry: &Entry, selected: bool, lit: bool, previews: &mut Previews, rendered: &mut usize) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    crate::a11y::list_item(&response, &entry.label, selected);
    crate::a11y::describe(&response, &entry.full_name);
    crate::a11y::own_focus(&response);
    let active = lit || response.hovered() || response.has_focus();
    if active || selected {
        ui.painter().rect_filled(rect, 5, if active { t.menu_hover } else { t.selected_row });
    }
    let ink = if active { t.menu_text } else { t.text };
    let rtl = widgets::rtl(ui);
    let art = Rect::from_center_size(pos2(if rtl { rect.right() - 26.0 } else { rect.left() + 26.0 }, rect.center().y), vec2(36.0, 36.0));
    match entry.target {
        Target::Folder(_, _) => {
            // Original folder glyph, drawn with the current theme's ink.
            let folder = art.shrink(8.0);
            ui.painter().rect_stroke(folder, 2, Stroke::new(1.5, ink), StrokeKind::Inside);
            ui.painter().rect_filled(Rect::from_min_size(folder.min - vec2(0.0, 3.0), vec2(9.0, 4.0)), 1, ink);
            icons::paint(
                ui.painter(),
                Rect::from_center_size(pos2(if rtl { rect.left() + 12.0 } else { rect.right() - 12.0 }, rect.center().y), vec2(12.0, 12.0)),
                if rtl { Icon::ChevronLeft } else { Icon::ChevronRight },
                ink,
            );
        }
        Target::Component(id) => {
            ui.painter().rect_filled(art, 4, Tokens::light().panel);
            ui.painter().rect_stroke(art, 4, Stroke::new(1.0, if selected { t.accent } else { t.border_strong }), StrokeKind::Inside);
            if ui.is_rect_visible(rect) && !previews.textures.contains_key(&id) {
                if *rendered < 4 {
                    let shown = if matches!(doc.node(id).map(|n| &n.kind), Some(NodeKind::ComponentSet { .. })) {
                        figcraft_engine::components::default_variant(doc, id).unwrap_or(id)
                    } else {
                        id
                    };
                    if previews.textures.len() >= 256 {
                        previews.textures.pop_first();
                    }
                    previews.textures.insert(id, super::assets_panel::thumbnail(ui.ctx(), doc, shown, 64.0 * previews.scale));
                    *rendered += 1;
                } else {
                    ui.ctx().request_repaint();
                }
            }
            if let Some(texture) = previews.textures.get(&id).and_then(Option::as_ref) {
                let size = texture.size_vec2();
                let inner = art.shrink(4.0);
                let fit = (inner.width() / size.x).min(inner.height() / size.y);
                ui.painter().image(
                    texture.id(),
                    Rect::from_center_size(art.center(), size * fit),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                icons::paint(ui.painter(), art.shrink(9.0), Icon::Component, t.component);
            }
            if selected {
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(pos2(if rtl { rect.left() + 12.0 } else { rect.right() - 12.0 }, rect.center().y), vec2(12.0, 12.0)),
                    Icon::Check,
                    ink,
                );
            }
        }
    }
    let label = widgets::elide(ui, &entry.label, (rect.width() - 80.0).max(20.0));
    let text = ui.painter().layout_no_wrap(label, regular(11.5), ink);
    let x = if rtl { art.left() - 8.0 - text.size().x } else { art.right() + 8.0 };
    ui.painter().galley(pos2(x, rect.center().y - text.size().y / 2.0), text, ink);
    response.on_hover_text(&entry.full_name)
}
