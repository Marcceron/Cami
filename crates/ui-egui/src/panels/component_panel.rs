//! Component, component-property and instance sections of the Design panel.
//!
//! - An instance: its main component (with a swap menu), variant dropdowns, property values,
//!   the selected layer's overrides, and Reset / Detach / Go to main / Push changes.
//! - A component or component set: its properties (add, rename, default, delete), Add variant
//!   (a lone main component becomes a set) and, for a set, a row per variant property whose Edit
//!   property window sets its default and renames and adds its values.
//! - Several main components: Combine as variants.
//! - A layer inside a component: bind its visibility / text / instance to a property, or make a
//!   frame a slot.
//! - A slot inside an instance (and an instance's slot properties): fill it with components
//!   (preferred ones first), select it, reset it to the main's default content.

use egui::{Id, Sense, Ui, vec2};
use figcraft_doc::{Document, Node, NodeId, NodeKind, PropDef, VariableType};
use figcraft_engine::cmd::component::{can_add_variant, can_combine_variants};
use figcraft_engine::components::{
    PROP_BINDING, boolean_variant_values, default_variant, inside_instance, instance_prop_list, owning_component, owning_instance, prop_list,
    slot_def, slot_edited, slots_of, variant_conflicts, variant_name, variant_options, variant_props, variant_set,
};
use serde_json::{Value, json};

use super::component_menu::{CompGroups, component_menu, preferred_menu};
use crate::FigApp;
use crate::i18n::{tr, tr_noop, trn};
use crate::icons::{self, Icon};
use crate::list_drag::ListDrag;
use crate::right::{menu_item, menu_popup, row, row_rect};
use crate::theme::{COMPONENT, Tokens, semibold};
use crate::widgets;

/// Entry point (called from the Design panel header for every selection).
pub fn instance_section(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId]) {
    let [id] = sel else {
        combine_ui(app, ui, doc, sel);
        instances_ui(app, ui, doc, sel);
        return;
    };
    let Some(n) = doc.node(*id) else { return };
    match &n.kind {
        NodeKind::Instance { .. } => instance_ui(app, ui, doc, n),
        NodeKind::ComponentSet { description } => {
            properties_ui(app, ui, doc, n.id);
            description_ui(app, ui, n.id, description);
        }
        NodeKind::Component { description, .. } => {
            match variant_set(doc, n.id) {
                Some(set) => current_variant_ui(app, ui, doc, n, set),
                None => properties_ui(app, ui, doc, n.id),
            }
            description_ui(app, ui, n.id, description);
        }
        _ => {}
    }
    if owning_instance(doc, n.id).is_some()
        && let Some((name, preferred)) = slot_def(doc, n.id)
    {
        slot_section(app, ui, doc, n.id, name, preferred);
    }
    if !matches!(n.kind, NodeKind::Instance { .. }) && n.source.is_some() && owning_instance(doc, n.id).is_some() {
        overrides_ui(app, ui, n);
    }
    if !matches!(n.kind, NodeKind::Component { .. } | NodeKind::ComponentSet { .. })
        && !inside_instance(doc, n.id)
        && owning_component(doc, n.id).is_some()
    {
        bind_ui(app, ui, doc, n);
    }
}

/// Two or more main components selected: a button combines them into a component set.
fn combine_ui(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId]) {
    if !can_combine_variants(doc, sel) {
        return;
    }
    row(ui, 32.0, |ui| {
        let label = crate::i18n::command("component.combineVariants", "Combine as variants");
        if widgets::dropdown(ui, &label, 160.0, Some(Icon::ComponentSet)).clicked() {
            app.run("component.combineVariants", json!({"ids": sel}));
        }
    });
}

/// A component's description: a multi-line field, saved when it loses focus.
fn description_ui(app: &mut FigApp, ui: &mut Ui, id: NodeId, description: &str) {
    widgets::separator(ui);
    widgets::sublabels(ui, tr("Description"), None);
    if let Some(new) = widgets::multiline_field(ui, Id::unique(("comp_desc", id)), description, tr("Describe how and when to use this component"), 3)
    {
        app.run("node.set", json!({"id": id, "props": {"description": new.chars().take(10_000).collect::<String>()}}));
    }
    ui.add_space(8.0);
}

/// Local components (and component sets, not their variants), for swap menus: (id, label), page
/// by page. Listed once per document revision (a file with thousands of layers isn't walked every
/// frame).
pub(crate) fn local_components(app: &FigApp, ui: &Ui, doc: &Document) -> std::sync::Arc<Vec<(NodeId, String)>> {
    type Cached = ((u64, u64), std::sync::Arc<Vec<(NodeId, String)>>);
    let key = app.session.ds().map(|d| (d.uid, d.revision)).unwrap_or_default();
    let id = Id::unique("component_panel_local_components");
    if let Some((k, list)) = ui.data(|d| d.get_temp::<Cached>(id))
        && k == key
    {
        return list;
    }
    let list = std::sync::Arc::new(list_components(doc));
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (key, list.clone())));
    list
}

fn list_components(doc: &Document) -> Vec<(NodeId, String)> {
    let mut out: Vec<(NodeId, String)> = Vec::new();
    for page in &doc.pages {
        for d in doc.subtree(*page) {
            let Some(n) = doc.node(d) else { continue };
            let is = match n.kind {
                NodeKind::Component { .. } => variant_set(doc, d).is_none(),
                NodeKind::ComponentSet { .. } => true,
                _ => false,
            };
            if is && !inside_instance(doc, d) {
                out.push((d, n.name.clone()));
            }
        }
    }
    out
}

/// A section header row with a title and a "+" button; returns the button response.
fn header_with_plus(ui: &mut Ui, title: &str, tip: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let mut plus = None;
    row(ui, 36.0, |ui| {
        ui.label(egui::RichText::new(title).font(semibold(11.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            plus = Some(icons::button(ui, Icon::Plus, 24.0, false, tip));
        });
    });
    match plus {
        Some(p) => p,
        None => ui.allocate_response(vec2(0.0, 0.0), Sense::hover()),
    }
}

fn type_icon(d: &PropDef) -> Icon {
    match d {
        PropDef::Boolean { .. } => Icon::Eye,
        PropDef::Text { .. } => Icon::Text,
        PropDef::InstanceSwap { .. } => Icon::Instance,
        PropDef::Variant { .. } => Icon::ComponentSet,
        PropDef::Slot { .. } => Icon::Slot,
    }
}

/// A selected slot inside an instance: its fill menu.
fn slot_section(app: &mut FigApp, ui: &mut Ui, doc: &Document, slot: NodeId, name: &str, preferred: &[NodeId]) {
    let t = Tokens::get(ui.ctx());
    let comps = local_components(app, ui, doc);
    widgets::separator(ui);
    row(ui, 36.0, |ui| {
        ui.label(egui::RichText::new(tr("Slot")).font(semibold(11.0)).color(t.text));
    });
    row(ui, 32.0, |ui| {
        prop_label(ui, name, Icon::Slot);
        let w = ui.available_width().max(60.0);
        slot_fill(app, ui, doc, slot, preferred, &comps, w);
    });
}

/// The fill menu of slot `slot` inside an instance: its preferred components first, then every
/// local component; select the slot; reset it to the main's default content.
fn slot_fill(app: &mut FigApp, ui: &mut Ui, doc: &Document, slot: NodeId, preferred: &[NodeId], comps: &[(NodeId, String)], w: f32) {
    let t = Tokens::get(ui.ctx());
    let edited = slot_edited(doc, slot);
    let label = match (edited, doc.node(slot).map_or(0, |n| n.children.len())) {
        (false, 0) => tr("Empty").to_string(),
        (false, _) => tr("Default content").to_string(),
        (true, k) => trn("{n} layers", k, &[]),
    };
    let resp = widgets::dropdown(ui, &label, w, Some(Icon::Slot)).on_hover_text(tr("Add content to this slot"));
    menu_popup(&resp).width(w.max(200.0)).show(|ui| {
        let insert = |app: &mut FigApp, c: NodeId| app.run("instance.slotInsert", json!({"id": slot, "component": c.0}));
        let heading = |ui: &mut Ui, text: &str| ui.label(egui::RichText::new(text).font(semibold(11.0)).color(t.text_secondary));
        if !preferred.is_empty() {
            heading(ui, tr("Preferred"));
            for c in preferred.iter().filter(|c| doc.contains(**c)) {
                let name = doc.node(*c).map(|n| n.name.clone()).unwrap_or_default();
                if menu_item(ui, &name, "") {
                    insert(app, *c);
                    ui.close();
                }
            }
        }
        heading(ui, tr("All components"));
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            // Never a component the slot is part of.
            for (c, name) in comps.iter().filter(|(c, _)| !doc.is_ancestor(*c, slot)) {
                if menu_item(ui, name, "") {
                    insert(app, *c);
                    ui.close();
                }
            }
        });
        if menu_item(ui, tr("Select slot"), "") {
            app.run("select.set", json!({"ids": [slot.0]}));
            ui.close();
        }
        if edited && menu_item(ui, tr("Reset slot"), "") {
            app.run("instance.resetSlot", json!({"id": slot.0}));
            ui.close();
        }
    });
}

/// Property-row actions and the editor beside the Design panel.
const BUTTON: f32 = 22.0;
const EDIT_W: f32 = 240.0;
const VALUES_H: f32 = 320.0;

/// One variant of a set selected: a Current variant section, a dropdown of each variant property
/// set to this variant's value; choosing another renames this variant only, so nothing moves
/// (#2349), then the set's other properties at their defaults (#3020). The set's properties are
/// edited on the set, which the section's button selects (#2346).
fn current_variant_ui(app: &mut FigApp, ui: &mut Ui, doc: &Document, variant: &Node, set: NodeId) {
    let t = Tokens::get(ui.ctx());
    widgets::separator(ui);
    if widgets::section_header(ui, tr("Current variant"), &[(Icon::ComponentSet, tr("Select component set"))], false) == Some(0) {
        app.run("select.set", json!({"ids": [set]}));
    }
    let pairs = variant_props(&variant.name);
    let options = variant_options(doc, set);
    let order: Vec<String> = options.iter().map(|(k, _)| k.clone()).collect();
    // A variant just added beside another types its first value in a field (Enter or a click
    // elsewhere renames it, Escape keeps the name it was given).
    let editing = app.ui.variant_value_edit.filter(|(id, _)| *id == variant.id).map(|(_, focused)| focused);
    for (i, (k, vals)) in options.iter().enumerate() {
        let cur = pairs.get(k).cloned().unwrap_or_default();
        row(ui, 32.0, |ui| {
            prop_label(ui, k, Icon::ComponentSet);
            let w = ui.available_width().max(60.0);
            if i == 0
                && let Some(focused) = editing
            {
                let (rect, _) = ui.allocate_exact_size(vec2(w, widgets::FIELD_H), Sense::hover());
                let id = Id::unique(("variant_value_edit", variant.id));
                let (done, open) = widgets::rename_field(ui, id, &cur, rect, crate::theme::regular(11.0), !focused);
                app.ui.variant_value_edit = open.then_some((variant.id, true));
                if let Some(value) = done.as_deref().map(str::trim).filter(|v| !v.contains([',', '=']) && *v != cur) {
                    let mut pairs = pairs.clone();
                    pairs.insert(k.clone(), value.to_string());
                    app.run("node.set", json!({"ids": [variant.id], "props": {"name": variant_name(&pairs, &order)}}));
                }
                return;
            }
            let resp = widgets::dropdown(ui, &cur, w, None).on_hover_text(tr("This variant's value"));
            menu_popup(&resp).show(|ui| {
                for v in vals {
                    if menu_item(ui, v, "") {
                        let mut pairs = pairs.clone();
                        pairs.insert(k.clone(), v.clone());
                        app.run("node.set", json!({"ids": [variant.id], "props": {"name": variant_name(&pairs, &order)}}));
                        ui.close();
                    }
                }
            });
        });
    }
    if variant_conflicts(doc, set).iter().any(|g| g.contains(&variant.id)) {
        widgets::note(ui, tr("Some variants have the same property values: give each one a unique combination"), t.warning);
    }
    // The set's other properties apply to this variant too, at their defaults: listed so they
    // don't look missing (#3020), edited on the set like the variant properties. A slot has no
    // default to show.
    for (k, d) in prop_list(doc, variant.id) {
        let value = match &d {
            PropDef::Variant { .. } | PropDef::Slot { .. } => continue,
            PropDef::Boolean { default } => (if *default { tr("True") } else { tr("False") }).to_string(),
            PropDef::Text { default } => default.clone(),
            PropDef::InstanceSwap { default, .. } => doc.node(*default).map(|n| n.name.clone()).unwrap_or_else(|| tr("Missing").into()),
        };
        row(ui, 32.0, |ui| {
            prop_label(ui, &k, type_icon(&d));
            let w = (ui.available_width() - widgets::PAD_RIGHT).max(0.0);
            let shown = widgets::elide(ui, &value, w);
            let resp = ui.label(egui::RichText::new(&shown).font(crate::theme::regular(11.0)).color(t.text));
            // The name is painted: read the two together.
            crate::a11y::label(&resp, &format!("{k}: {value}"));
            if shown != value {
                resp.on_hover_text(&value);
            }
        });
    }
}

/// Where `owner`'s shared (non-variant) properties are read: they live on every variant of a set,
/// so its first one; a lone component's are its own.
fn first_component(doc: &Document, owner: NodeId) -> Option<NodeId> {
    match doc.node(owner).map(|n| &n.kind) {
        Some(NodeKind::ComponentSet { .. }) => doc
            .node(owner)
            .and_then(|s| s.children.iter().copied().find(|c| matches!(doc.node(*c).map(|n| &n.kind), Some(NodeKind::Component { .. })))),
        _ => Some(owner),
    }
}

/// A property row's edit button: it opens the property's Edit property window, or closes it.
fn edit_button(app: &mut FigApp, ui: &mut Ui, owner: NodeId, name: &str) {
    let editing = app.ui.prop_edit.as_ref().is_some_and(|e| e.owner == owner && e.name == name);
    let edit = icons::button(ui, Icon::Adjust, BUTTON, editing, tr("Edit property"));
    if edit.clicked() {
        let doc = app.session.ds().map_or(0, |d| d.uid);
        app.ui.prop_edit = (!editing).then(|| PropEdit::new(doc, owner, name, edit.rect));
    } else if editing && let Some(e) = app.ui.prop_edit.as_mut() {
        // The window closes on a press outside it, except on the button that toggles it.
        e.button = edit.rect;
    }
}

/// One compact property row: its type is painted beside the name and its values form a summary.
/// The complete label remains available to assistive technology and on hover when elided.
fn property_summary(ui: &mut Ui, name: &str, value: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let label = format!("{name} · {value}");
    let width = (ui.available_width() - 2.0 * BUTTON - 2.0 * widgets::GUTTER).max(24.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, widgets::FIELD_H), Sense::click());
    ui.painter().rect_filled(rect, 7, if response.hovered() { t.hover } else { t.field });
    let rtl = widgets::rtl(ui);
    let start = egui::pos2(if rtl { rect.right() - 6. } else { rect.left() + 6. }, rect.center().y);
    let room = (width - 12.).max(12.);
    let shown = widgets::elide(ui, name, room);
    let font = crate::theme::regular(11.);
    let text = crate::bidi::paint_name_from(ui.painter(), start, rtl, &shown, font.clone(), t.text, room);
    let summary = format!(" · {value}");
    let extra = (room - text.width()).max(0.);
    let suffix = widgets::elide(ui, &summary, extra);
    if extra > 12. {
        let at = egui::pos2(if rtl { text.left() } else { text.right() }, start.y);
        crate::bidi::paint_name_from(ui.painter(), at, rtl, &suffix, font, t.text_secondary, extra);
    }
    crate::a11y::property_button(&response, &label, name);
    if shown != name {
        response.on_hover_ui(|ui| {
            ui.label(name);
            ui.label(value);
        })
    } else if suffix != summary {
        response.on_hover_text(label)
    } else {
        response
    }
}

fn summary_editor(app: &mut FigApp, owner: NodeId, name: &str, response: &egui::Response) {
    if response.clicked() {
        let editing = app.ui.prop_edit.as_ref().is_some_and(|e| e.owner == owner && e.name == name);
        let doc = app.session.ds().map_or(0, |d| d.uid);
        app.ui.prop_edit = (!editing).then(|| PropEdit::new(doc, owner, name, response.rect));
    }
}

/// A named two-state variant control; mixed selection has a centered thumb and a mixed value.
fn variant_toggle(ui: &mut Ui, name: &str, state: Option<bool>, on: &str, off: &str) -> bool {
    let t = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), widgets::FIELD_H), Sense::click());
    crate::a11y::checkbox_tri(&response, name, state);
    let rtl = widgets::rtl(ui);
    let x = if rtl { rect.right() - 30.0 } else { rect.left() };
    let track = egui::Rect::from_center_size(egui::pos2(x + 15.0, rect.center().y), vec2(30.0, 16.0));
    ui.painter().rect_filled(track, 8, if state == Some(true) { t.accent } else { t.field });
    ui.painter().rect_stroke(track, 8, egui::Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
    let offset = match state {
        Some(true) => {
            if rtl {
                8.0
            } else {
                22.0
            }
        }
        Some(false) => {
            if rtl {
                22.0
            } else {
                8.0
            }
        }
        None => 15.0,
    };
    ui.painter().circle_filled(egui::pos2(x + offset, rect.center().y), 5.0, if state == Some(true) { t.accent_on } else { t.text });
    let value = match state {
        Some(true) => on,
        Some(false) => off,
        None => tr("Mixed"),
    };
    ui.painter().text(
        egui::pos2(if rtl { x - 8.0 } else { x + 38.0 }, rect.center().y),
        if rtl { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER },
        value,
        crate::theme::regular(11.0),
        t.text,
    );
    response.clicked()
}

/// Properties of a component or component set.
fn properties_ui(app: &mut FigApp, ui: &mut Ui, doc: &Document, owner: NodeId) {
    let t = Tokens::get(ui.ctx());
    let is_set = matches!(doc.node(owner).map(|n| &n.kind), Some(NodeKind::ComponentSet { .. }));
    let first = first_component(doc, owner);
    let defs = first.map(|c| prop_list(doc, c)).unwrap_or_default();
    let variants = if is_set { variant_options(doc, owner) } else { Vec::new() };
    let comps = local_components(app, ui, doc);
    widgets::separator(ui);
    let existing: Vec<String> = defs.iter().map(|(k, _)| k.clone()).chain(variants.iter().map(|(k, _)| k.clone())).collect();
    let fresh = (1..).map(|k| format!("Property {k}")).find(|n| !existing.contains(n)).unwrap_or_else(|| "Property".into());
    let plus = header_with_plus(ui, tr("Properties"), tr("Create component property"));
    menu_popup(&plus).width(180.0).show(|ui| {
        let swap_default = comps.iter().map(|(c, _)| *c).find(|c| *c != owner && first != Some(*c));
        let items: [(&str, &str, Value); 4] = [
            (tr("Boolean"), "boolean", json!(true)),
            (if is_set { tr("Variant") } else { tr("Variant (creates a component set)") }, "variant", json!("Default")),
            (tr("Text"), "text", json!("Text")),
            (tr("Instance swap"), "instanceSwap", swap_default.map(|c| json!(c.0)).unwrap_or(Value::Null)),
        ];
        for (label, ty, default) in items {
            if ty == "instanceSwap" && default.is_null() {
                ui.label(egui::RichText::new(tr("Instance swap (no other component)")).color(t.text_tertiary));
                continue;
            }
            if menu_item(ui, label, "") {
                if let Some(created) = app.run("component.addProperty", json!({"id": owner, "name": fresh, "type": ty, "default": default})) {
                    let owner = created["id"].as_u64().map(NodeId).unwrap_or(owner);
                    app.run("select.set", json!({"ids": [owner]}));
                    let doc = app.session.ds().map_or(0, |d| d.uid);
                    app.ui.prop_edit = Some(PropEdit::new(doc, owner, &fresh, ui.min_rect().union(plus.rect)));
                }
                ui.close();
            }
        }
    });
    if defs.is_empty() && variants.is_empty() {
        widgets::note(ui, tr("Add properties to make instances configurable"), t.text_tertiary);
    }
    if is_set && !variant_conflicts(doc, owner).is_empty() {
        widgets::note(ui, tr("Some variants have the same property values: give each one a unique combination"), t.warning);
    }
    // Variant properties: one compact summary per row; click it to edit the name and values.
    // Dragged by their left margin to
    // reorder them (only among themselves: the shared ones keep the engine's order).
    let mut drag = ListDrag::in_order(ui, ("variant_props", owner));
    for (i, (k, vals)) in variants.iter().enumerate() {
        let header = row_rect(ui, 32.0, |ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            let icon = if boolean_variant_values(vals).is_some() { Icon::Eye } else { Icon::ComponentSet };
            icons::paint(ui.painter(), ir, icon, t.component);
            let summary = property_summary(ui, k, &vals.join(", "));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Minus, BUTTON, false, tr("Delete property")).clicked() {
                    app.run("component.deleteProperty", json!({"id": owner, "name": k}));
                }
                edit_button(app, ui, owner, k);
            });
            summary_editor(app, owner, k, &summary);
        });
        drag.row(ui, i, header, header, || k.clone());
    }
    if let Some((from, to)) = drag.finish(ui)
        && let Some((k, _)) = variants.get(from)
    {
        app.run("component.editProperty", json!({"id": owner, "name": k, "index": to}));
    }
    // Shared properties.
    for (k, d) in &defs {
        if matches!(d, PropDef::Variant { .. }) {
            continue;
        }
        row(ui, 32.0, |ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            icons::paint(ui.painter(), ir, type_icon(d), COMPONENT);
            let value = match d {
                PropDef::Boolean { default } => {
                    if *default {
                        tr("True").to_owned()
                    } else {
                        tr("False").to_owned()
                    }
                }
                PropDef::Text { default } => default.clone(),
                PropDef::InstanceSwap { default, .. } => doc.node(*default).map(|n| n.name.clone()).unwrap_or_else(|| tr("Missing").into()),
                PropDef::Slot { .. } => tr("Slot").into(),
                PropDef::Variant { .. } => String::new(),
            };
            let summary = property_summary(ui, k, &value);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Minus, BUTTON, false, tr("Delete property")).clicked() {
                    app.run("component.deleteProperty", json!({"id": owner, "name": k}));
                }
                edit_button(app, ui, owner, k);
            });
            summary_editor(app, owner, k, &summary);
        });
    }
    // A lone main component too: Add variant makes it a set of itself and the new variant.
    if can_add_variant(doc, owner) {
        row(ui, 32.0, |ui| {
            if widgets::dropdown(ui, tr("Add variant"), 120.0, Some(Icon::Plus)).clicked() {
                app.run("component.addVariant", json!({"id": owner}));
            }
        });
    }
}

/// The Edit property window of one property (#2345), opened from its row beside the Design panel:
/// its name, and a variant property's default and values, or another property's default and (an
/// instance swap's or a slot's) preferred components.
pub struct PropEdit {
    /// The document it edits: another tab in front closes it.
    doc: u64,
    pub owner: NodeId,
    pub name: String,
    /// The row's button that opened it: the window opens level with it, and a press on it toggles
    /// the window instead of closing it.
    button: egui::Rect,
    pop: crate::popover::Popover,
}

impl PropEdit {
    fn new(doc: u64, owner: NodeId, name: &str, button: egui::Rect) -> Self {
        let pop = crate::popover::Popover::new(("prop_edit", owner), tr("Edit property")).width(EDIT_W);
        PropEdit { doc, owner, name: name.to_string(), button, pop }
    }
}

/// Renames property `name` of `owner`; the Edit property window follows a renamed property.
fn rename_property(app: &mut FigApp, owner: NodeId, name: &str, new_name: &str) -> bool {
    let done = app.run("component.editProperty", json!({"id": owner, "name": name, "newName": new_name})).is_some();
    if done && let Some(e) = app.ui.prop_edit.as_mut().filter(|e| e.owner == owner && e.name == name) {
        e.name = new_name.trim().to_string();
    }
    done
}

/// The property an Edit property window shows.
enum Edited {
    /// A variant property: its values and its default (the top-left variant's).
    Variant { values: Vec<String>, default: String },
    /// A boolean, text, instance swap or slot property.
    Shared(PropDef),
}

/// What the Edit property window asked for this frame.
enum PropAct {
    Rename(String),
    Default(Value),
    Preferred(Vec<u64>),
    RenameValue(String, String),
    AddValue,
}

/// The Edit property window (call once per frame). It closes when its component is no longer the
/// selection, another file is in front or the property is gone.
pub fn prop_edit_window(app: &mut FigApp, ctx: &egui::Context) {
    let Some(mut e) = app.ui.prop_edit.take() else { return };
    let Ok((uid, doc)) = app.session.ds().map(|d| (d.uid, d.doc.clone())) else { return };
    if uid != e.doc || app.session.selection() != [e.owner] {
        return;
    }
    let edited = match variant_options(&doc, e.owner).into_iter().find(|(k, _)| *k == e.name) {
        Some((_, values)) => {
            let default = default_variant(&doc, e.owner).and_then(|d| doc.node(d)).and_then(|n| variant_props(&n.name).get(&e.name).cloned());
            let default = default.or_else(|| values.first().cloned()).unwrap_or_default();
            Edited::Variant { values, default }
        }
        None => {
            let def = first_component(&doc, e.owner).and_then(|c| prop_list(&doc, c).into_iter().find(|(k, _)| *k == e.name));
            let Some((_, def)) = def else { return };
            Edited::Shared(def)
        }
    };
    let t = Tokens::get(ctx);
    let screen = ctx.content_rect();
    // Beside the Design panel, level with the row's button.
    let panel = if app.ui.mirrored {
        app.ui.right_panel_rect.map_or_else(|| egui::Rangef::new(screen.min.x, screen.min.x + app.ui.right_width), |r| r.x_range())
    } else {
        egui::Rangef::new(screen.max.x - app.ui.right_width, screen.max.x)
    };
    let x = crate::popover::beside_panel(panel, EDIT_W, 8.0, app.ui.mirrored);
    let (owner, name) = (e.owner, e.name.clone());
    let first = first_component(&doc, owner);
    let mut act = None;
    let held = [e.button];
    let hold = crate::popover::Hold { rects: &held, escape: crate::a11y::field_focused(ctx) };
    let closed = e.pop.show(ctx, crate::popover::Open::At(egui::pos2(x, e.button.min.y - 8.0)), hold, |ui| {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            super::proto_panel::field_name(ui, tr("Name"));
            if let Some(nn) = widgets::text_field(ui, Id::unique(("prop_edit_name", owner, name.as_str())), &name, ui.available_width(), tr("Name")) {
                act = Some(PropAct::Rename(nn));
            }
        });
        ui.add_space(4.0);
        match &edited {
            Edited::Variant { values, default } => {
                widgets::label(ui, tr("Default value (the top-left variant)"), t.text_secondary);
                if let Some((on, off)) = boolean_variant_values(values) {
                    let state = default == on;
                    if variant_toggle(ui, &name, Some(state), on, off) {
                        act = Some(PropAct::Default(json!(if state { off } else { on })));
                    }
                } else {
                    let resp = widgets::dropdown(ui, default, w, None);
                    crate::a11y::combo(&resp, tr("Default value (the top-left variant)"), default, crate::a11y::menu_open(&resp));
                    menu_popup(&resp).width(w).show(|ui| {
                        for v in values {
                            if menu_item(ui, v, "") {
                                act = Some(PropAct::Default(json!(v)));
                                ui.close();
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                widgets::label(ui, tr("Values"), t.text_secondary);
                // Many values scroll, so the button under them stays on the screen.
                egui::ScrollArea::vertical().max_height(VALUES_H).auto_shrink([false, true]).show(ui, |ui| {
                    for v in values {
                        let id = Id::unique(("prop_edit_value", owner, name.as_str(), v.as_str()));
                        if let Some(nv) = widgets::text_field(ui, id, v, w, tr("Value"))
                            && nv != *v
                        {
                            act = Some(PropAct::RenameValue(v.clone(), nv));
                        }
                    }
                });
                ui.add_space(4.0);
                if widgets::button(ui, tr("Add variant with a new value"), false, true).clicked() {
                    act = Some(PropAct::AddValue);
                }
            }
            Edited::Shared(def) => {
                let comps = local_components(app, ui, &doc);
                match def {
                    PropDef::Boolean { default } => {
                        widgets::label(ui, tr("Default"), t.text_secondary);
                        let label = if *default { tr("True") } else { tr("False") };
                        if widgets::checkbox(ui, *default, label) {
                            act = Some(PropAct::Default(json!(!default)));
                        }
                    }
                    PropDef::Text { default } => {
                        widgets::label(ui, tr("Default"), t.text_secondary);
                        if let Some(v) = widgets::text_field(ui, Id::unique(("prop_edit_default", owner, name.as_str())), default, w, tr("Default")) {
                            act = Some(PropAct::Default(json!(v)));
                        }
                    }
                    PropDef::InstanceSwap { default, .. } => {
                        ui.horizontal(|ui| {
                            super::proto_panel::field_name(ui, tr("Value"));
                            let w = ui.available_width();
                            let label = doc.node(*default).map(|n| n.name.clone()).unwrap_or_else(|| tr("Missing").into());
                            let resp = widgets::dropdown(ui, &label, w, None);
                            crate::a11y::combo(&resp, &name, &label, crate::a11y::menu_open(&resp));
                            // A file with many components (an icon library) scrolls instead of running off the screen.
                            let all = || vec![(None, all_components(&comps))];
                            if let Some(c) = component_menu(ui, &doc, &resp, w, all, |c| c == *default).filter(|c| c != default) {
                                act = Some(PropAct::Default(json!(c.0)));
                            }
                        });
                    }
                    PropDef::Variant { .. } | PropDef::Slot { .. } => {}
                }
                if let PropDef::Slot { preferred } | PropDef::InstanceSwap { preferred, .. } = def {
                    ui.add_space(4.0);
                    widgets::label(ui, tr("Preferred components"), t.text_secondary);
                    let tip = if matches!(def, PropDef::Slot { .. }) {
                        tr("Offered first when filling the slot (any content is allowed)")
                    } else {
                        tr("Offered first when swapping the instance (any component is allowed)")
                    };
                    let label = match preferred.len() {
                        0 => tr("No preferred components").to_string(),
                        k => trn("{n} preferred components", k, &[]),
                    };
                    let resp = widgets::dropdown(ui, &label, w, None).on_hover_text(tip);
                    crate::a11y::combo(&resp, tr("Preferred components"), &label, crate::a11y::menu_open(&resp));
                    let available = || {
                        vec![(None, comps.iter().filter(|(c, _)| *c != owner && first != Some(*c)).map(|(c, name)| (*c, name.as_str())).collect())]
                    };
                    if let Some(c) = preferred_menu(ui, &doc, &resp, w, available, |c| preferred.contains(&c)) {
                        act = Some(PropAct::Preferred(
                            preferred.iter().filter(|p| **p != c).map(|p| p.0).chain((!preferred.contains(&c)).then_some(c.0)).collect(),
                        ));
                    }
                }
            }
        }
    });
    if !closed {
        app.ui.prop_edit = Some(e);
    }
    match act {
        Some(PropAct::Rename(nn)) => {
            rename_property(app, owner, &name, &nn);
        }
        Some(PropAct::Default(v)) => {
            app.run("component.editProperty", json!({"id": owner, "name": name, "default": v}));
        }
        Some(PropAct::Preferred(ids)) => {
            app.run("component.editProperty", json!({"id": owner, "name": name, "preferred": ids}));
        }
        Some(PropAct::RenameValue(v, nv)) => {
            app.run("component.editProperty", json!({"id": owner, "name": name, "value": v, "newValue": nv}));
        }
        Some(PropAct::AddValue) => {
            let Edited::Variant { values, .. } = &edited else { return };
            let nv = (values.len() + 1..).map(|n| format!("Value {n}")).find(|n| !values.contains(n)).unwrap_or_default();
            // The new variant is selected; the window edits the set, so the set stays selected.
            if app.run("component.addVariant", json!({"id": owner, "property": name, "value": nv})).is_some() {
                app.run("select.set", json!({"ids": [owner]}));
            }
        }
        None => {}
    }
}

/// Bind a layer inside a component to a component property.
fn bind_ui(app: &mut FigApp, ui: &mut Ui, doc: &Document, n: &Node) {
    let t = Tokens::get(ui.ctx());
    let Some(comp) = owning_component(doc, n.id) else { return };
    let defs = prop_list(doc, comp);
    widgets::separator(ui);
    row(ui, 36.0, |ui| {
        ui.label(egui::RichText::new(tr("Component property")).font(semibold(11.0)).color(t.text));
    });
    for field in bind_fields(n) {
        bind_row(app, ui, n, &defs, field);
    }
    slot_name_row(app, ui, doc, n);
}

/// A field of a layer a component property can control: (field, label, property type). The
/// English label also names a new property (document content); it shows translated.
type BindField = (&'static str, &'static str, &'static str);

/// The fields of layer `n` that component properties can control.
fn bind_fields(n: &Node) -> Vec<BindField> {
    let mut fields: Vec<BindField> = vec![("visible", tr_noop("Visibility"), "boolean")];
    if n.kind.text().is_some() {
        fields.push(("characters", tr_noop("Text"), "text"));
    }
    if matches!(n.kind, NodeKind::Instance { .. }) {
        fields.push(("mainComponent", tr_noop("Instance"), "instanceSwap"));
    }
    if matches!(n.kind, NodeKind::Frame) {
        fields.push(("slot", tr_noop("Slot"), "slot"));
    }
    fields
}

/// `base`, or `base 2`, `base 3`…: the first name no property in `defs` has.
fn fresh_name(base: &str, defs: &[(String, PropDef)]) -> String {
    (1..).map(|k| if k == 1 { base.to_string() } else { format!("{base} {k}") }).find(|x| !defs.iter().any(|(k, _)| k == x)).unwrap_or_default()
}

/// The row of one field of layer `n`: its icon, its label and a menu that binds it to a property
/// of type `ty` (or makes one).
fn bind_row(app: &mut FigApp, ui: &mut Ui, n: &Node, defs: &[(String, PropDef)], field: BindField) {
    let t = Tokens::get(ui.ctx());
    let (key, label, _) = field;
    let bound = n.prop_refs.get(key).cloned();
    row(ui, 32.0, |ui| {
        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        let icon = match key {
            "visible" => Icon::Eye,
            "characters" => Icon::Text,
            "slot" => Icon::Slot,
            _ => Icon::Instance,
        };
        icons::paint(ui.painter(), ir, icon, if bound.is_some() { COMPONENT } else { t.icon_secondary });
        widgets::label(ui, tr(label), t.text_secondary);
        let shown = bound.clone().unwrap_or_else(|| tr("Not bound").into());
        let resp = widgets::dropdown(ui, &shown, 120.0, None).on_hover_text(tr("Apply a component property"));
        crate::a11y::combo(&resp, tr(label), &shown, crate::a11y::menu_open(&resp));
        menu_popup(&resp).width(180.0).show(|ui| bind_menu(app, ui, n, defs, field, bound.is_some()));
    });
}

/// The menu of a field's row ([`bind_row`]): the properties of its type, then making one (a slot
/// is named first, in [`slot_name_row`]), renaming a slot (in the same field) and unbinding
/// (removing the slot).
fn bind_menu(app: &mut FigApp, ui: &mut Ui, n: &Node, defs: &[(String, PropDef)], (key, label, ty): BindField, bound: bool) {
    let fits = |d: &PropDef| {
        matches!(
            (ty, d),
            ("boolean", PropDef::Boolean { .. })
                | ("text", PropDef::Text { .. })
                | ("instanceSwap", PropDef::InstanceSwap { .. })
                | ("slot", PropDef::Slot { .. })
        )
    };
    for (k, _) in defs.iter().filter(|(_, d)| fits(d)) {
        if menu_item(ui, k, "") {
            app.run("component.bindProperty", json!({"layer": n.id, "property": k, "field": key}));
            ui.close();
        }
    }
    let slot = ty == "slot";
    if slot && !bound && menu_item(ui, tr("Make slot"), "") {
        let base = if n.name.trim().is_empty() { label } else { n.name.as_str() };
        ui.data_mut(|d| d.insert_temp(slot_naming_id(n.id), SlotNaming { name: fresh_name(base, defs), focus: true, renaming: None }));
        ui.close();
    }
    if slot
        && bound
        && let Some(old) = n.prop_refs.get(key)
        && menu_item(ui, tr("Rename slot"), "")
    {
        ui.data_mut(|d| d.insert_temp(slot_naming_id(n.id), SlotNaming { name: old.clone(), focus: true, renaming: Some(old.clone()) }));
        ui.close();
    }
    if !slot && menu_item(ui, tr("Create property…"), "") {
        app.run("component.addProperty", json!({"id": n.id, "name": fresh_name(label, defs), "type": ty}));
        ui.close();
    }
    if slot && bound && menu_item(ui, tr("Remove slot"), "") {
        app.run("component.removeSlot", json!({"id": n.id}));
        ui.close();
    }
    if !slot && bound && menu_item(ui, tr("Detach property"), "") {
        app.run("component.bindProperty", json!({"layer": n.id, "property": null, "field": key}));
        ui.close();
    }
}

/// The slot name being typed for a frame, by Make slot or Rename slot.
#[derive(Clone)]
struct SlotNaming {
    name: String,
    /// The field takes the keyboard next frame.
    focus: bool,
    /// The slot's name before, when renaming it; `None` when making it.
    renaming: Option<String>,
}

/// Where Make slot and Rename slot keep the name being typed for frame `id`.
fn slot_naming_id(id: NodeId) -> Id {
    Id::unique(("make_slot_name", id))
}

/// The naming step of Make slot or Rename slot, once picked for frame `n`: a name field that takes
/// the keyboard with the suggested (or current) name selected, and a Make slot (or Rename) button.
/// Enter or the button makes the slot with that name, or renames its property through
/// [`rename_property`], which keeps its place in the list; Escape cancels.
fn slot_name_row(app: &mut FigApp, ui: &mut Ui, doc: &Document, n: &Node) {
    let id = slot_naming_id(n.id);
    let Some(SlotNaming { mut name, mut focus, renaming }) = ui.data(|d| d.get_temp::<SlotNaming>(id)) else { return };
    // Closes once the frame is no longer what it was picked for: made a slot, or its slot removed
    // or renamed elsewhere (undo, the Properties list).
    let mut open = n.prop_refs.get("slot") == renaming.as_ref();
    row(ui, 32.0, |ui| {
        ui.add_space(22.0);
        let w = (ui.available_width() - 96.0).max(60.0);
        let field = id.with("field");
        // Asked for until it has it: the click that picked Make slot takes the focus away again.
        if focus && !crate::a11y::field_focused(ui.ctx()) {
            ui.memory_mut(|m| m.request_focus(field));
            widgets::select_all_next(ui, field, &name);
        }
        let r = widgets::text_input(ui, field, &mut name, w, tr("Slot name"));
        crate::a11y::text(&r, tr("Slot name"), &name);
        focus &= !r.has_focus();
        let ok = !name.trim().is_empty();
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let label = if renaming.is_some() { tr("Rename") } else { tr("Make slot") };
        let make = widgets::button(ui, label, true, ok).clicked() || (enter && ok);
        // A refused name (one taken) keeps the field open to fix it.
        let done = match &renaming {
            _ if !make => false,
            None => app.run("component.makeSlot", json!({"id": n.id, "name": name.trim()})).is_some(),
            Some(old) if old == name.trim() => true,
            Some(old) => {
                let comp = owning_component(doc, n.id).unwrap_or(n.id);
                rename_property(app, variant_set(doc, comp).unwrap_or(comp), old, name.trim())
            }
        };
        if done {
            open = false;
        }
        if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
    });
    ui.data_mut(|d| {
        if open {
            d.insert_temp(id, SlotNaming { name, focus, renaming });
        } else {
            d.remove::<SlotNaming>(id);
        }
    });
}

/// Overridden property groups of a layer inside an instance, each with a reset button.
fn overrides_ui(app: &mut FigApp, ui: &mut Ui, n: &Node) {
    let t = Tokens::get(ui.ctx());
    let groups: Vec<String> = n.overrides.iter().filter(|g| figcraft_engine::components::OVERRIDE_GROUPS.contains(&g.as_str())).cloned().collect();
    if groups.is_empty() {
        return;
    }
    widgets::separator(ui);
    row(ui, 36.0, |ui| {
        ui.label(egui::RichText::new(tr("Overrides")).font(semibold(11.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, Icon::Reset, 24.0, false, tr("Reset all overrides on this layer")).clicked() {
                app.run("component.resetOverride", json!({"id": n.id}));
            }
        });
    });
    for g in groups {
        row(ui, 26.0, |ui| {
            widgets::label(ui, &group_label(&g), t.text_secondary);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, 20.0, false, tr("Reset this override")).clicked() {
                    app.run("component.resetOverride", json!({"id": n.id, "group": g}));
                }
            });
        });
    }
}

fn group_label(g: &str) -> String {
    match g {
        "fills" => tr("Fill"),
        "strokes" => tr("Stroke"),
        "effects" => tr("Effects"),
        "opacity" => tr("Opacity & blend"),
        "visible" => tr("Visibility"),
        "locked" => tr("Locked"),
        "name" => tr("Layer name"),
        "corners" => tr("Corner radius"),
        "characters" => tr("Text content"),
        "textStyle" => tr("Text style"),
        "padding" => tr("Padding"),
        "gap" => tr("Gap"),
        "alignment" => tr("Alignment"),
        "grids" => tr("Layout grids"),
        "exports" => tr("Export settings"),
        "interactions" => tr("Interactions"),
        "modes" => tr("Variable modes"),
        "size" => tr("Size"),
        "resizing" => tr("Resizing"),
        "position" => tr("Position"),
        "component" => tr("Swapped instance"),
        "props" => tr("Instance properties"),
        "slot" => tr("Slot content"),
        other => other,
    }
    .to_string()
}

/// The instance section: main component + swap, variants, properties, actions.
fn instance_ui(app: &mut FigApp, ui: &mut Ui, doc: &Document, n: &Node) {
    let t = Tokens::get(ui.ctx());
    let NodeKind::Instance { component, .. } = &n.kind else { return };
    let id = n.id;
    let missing = !doc.contains(*component);
    let set = variant_set(doc, *component);
    let comp_name = set.or(Some(*component)).and_then(|c| doc.node(c)).map(|c| c.name.clone()).unwrap_or_else(|| tr("Main component deleted").into());
    let comps = local_components(app, ui, doc);
    let nested = inside_instance(doc, id);
    widgets::separator(ui);
    row(ui, 36.0, |ui| {
        ui.label(egui::RichText::new(if nested { tr("Nested instance") } else { tr("Instance") }).font(semibold(11.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let more = icons::button(ui, Icon::Dots, 24.0, false, tr("More instance actions"));
            menu_popup(&more).width(220.0).show(|ui| {
                if !missing && menu_item(ui, tr("Go to main component"), crate::shortcuts::shortcut("component.goToMain").unwrap_or("")) {
                    app.run("component.goToMain", json!({"id": id}));
                    ui.close();
                }
                if !missing && menu_item(ui, tr("Push changes to main component"), "") {
                    app.run("component.pushChanges", json!({"id": id}));
                    ui.close();
                }
                if missing && !nested && menu_item(ui, tr("Restore main component"), "") {
                    app.run("component.restoreMain", json!({"id": id}));
                    ui.close();
                }
                if menu_item(ui, tr("Reset all changes"), "") {
                    app.run("component.resetInstance", json!({"ids": [id]}));
                    ui.close();
                }
                if !nested && menu_item(ui, tr("Detach instance"), "Alt+Cmd+B") {
                    app.run("component.detach", json!({"ids": [id]}));
                    ui.close();
                }
            });
            if !nested && icons::button(ui, Icon::Detach, 24.0, false, crate::shortcuts::tip(tr("Detach instance"), "component.detach")).clicked() {
                app.run("component.detach", json!({"ids": [id]}));
            }
            if icons::button(ui, Icon::Reset, 24.0, false, tr("Reset all changes")).clicked() {
                app.run("component.resetInstance", json!({"ids": [id]}));
            }
        });
    });
    // Main component with a swap menu, and "go to main".
    row(ui, 32.0, |ui| {
        let w = (ui.available_width() - 32.0).max(80.0);
        let resp = widgets::dropdown(ui, &comp_name, w, Some(Icon::Instance)).on_hover_text(tr("Swap instance"));
        let current = |c: NodeId| Some(c) == set || c == *component;
        if let Some(c) = component_menu(ui, doc, &resp, w.max(200.0), || by_page(doc, &comps), current).filter(|c| !current(*c)) {
            app.run("instance.swap", json!({"ids": [id], "component": c.0}));
        }
        if missing {
            if icons::button(ui, Icon::Component, 24.0, false, tr("Restore main component")).clicked() {
                app.run("component.restoreMain", json!({"id": id}));
            }
        } else if icons::button(ui, Icon::Component, 24.0, false, crate::shortcuts::tip(tr("Go to main component"), "component.goToMain")).clicked() {
            app.run("component.goToMain", json!({"id": id}));
        }
    });
    // The main component's description (the set's when the variant has none).
    let desc = [Some(*component), set]
        .into_iter()
        .flatten()
        .filter_map(|c| match doc.node(c).map(|n| &n.kind) {
            Some(NodeKind::Component { description, .. } | NodeKind::ComponentSet { description }) => Some(description.trim().to_string()),
            _ => None,
        })
        .find(|d| !d.is_empty());
    if let Some(d) = desc {
        ui.horizontal(|ui| {
            ui.add_space(crate::widgets::PAD);
            ui.add(egui::Label::new(egui::RichText::new(d).font(crate::theme::regular(11.0)).color(t.text_secondary)).wrap());
        });
        ui.add_space(4.0);
    }
    // A nested instance inside a main component can expose its properties on the main's instances.
    if nested_in_main(doc, id) {
        row(ui, 32.0, |ui| {
            if widgets::checkbox(ui, n.exposed, tr("Expose properties to instances")) {
                app.run("component.exposeInstance", json!({"id": id, "exposed": !n.exposed}));
            }
        });
    }
    instance_props(app, ui, doc, &[n.id], &comps);
    // Exposed nested instances: their properties, under their names.
    if !nested {
        for c in figcraft_engine::components::exposed_copies(doc, id) {
            let Some(cn) = doc.node(c) else { continue };
            row(ui, 28.0, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                icons::paint(ui.painter(), r, Icon::Instance, crate::theme::COMPONENT);
                ui.label(egui::RichText::new(&cn.name).font(semibold(11.0)).color(t.text));
            });
            instance_props(app, ui, doc, &[cn.id], &comps);
        }
    }
}

/// An instance placed inside a main component (not inside another instance).
fn nested_in_main(doc: &Document, id: NodeId) -> bool {
    !inside_instance(doc, id) && figcraft_engine::components::owning_component(doc, id).is_some_and(|c| c != id)
}

/// The Instance section for a selection of two or more instances: the properties they share. A
/// selection with any other layer shows nothing.
fn instances_ui(app: &mut FigApp, ui: &mut Ui, doc: &Document, sel: &[NodeId]) {
    if sel.len() < 2 || !sel.iter().all(|id| matches!(doc.node(*id).map(|n| &n.kind), Some(NodeKind::Instance { .. }))) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let comps = local_components(app, ui, doc);
    widgets::separator(ui);
    row(ui, 36.0, |ui| {
        ui.label(egui::RichText::new(tr("Instance")).font(semibold(11.0)).color(t.text));
    });
    instance_props(app, ui, doc, sel, &comps);
}

/// A variant property the selected instances share: the values every one of their sets has, and
/// the current value, None when it differs between them (Mixed).
struct SharedVariantProp {
    name: String,
    values: Vec<String>,
    current: Option<String>,
}

/// A boolean, text, instance-swap or slot property the selected instances share, by name and type:
/// its definition (the first instance's) and the value, None when it differs between them (Mixed).
struct SharedProp {
    name: String,
    def: PropDef,
    value: Option<Value>,
}

/// The variant and other properties of instance `id` with its own values (a property it doesn't
/// set has its default). None when `id` isn't an instance.
fn own_props(doc: &Document, id: NodeId) -> Option<(Vec<SharedVariantProp>, Vec<SharedProp>)> {
    let Some(NodeKind::Instance { component, props }) = doc.node(id).map(|n| &n.kind) else { return None };
    let current = doc.node(*component).map(|c| variant_props(&c.name)).unwrap_or_default();
    let variants = variant_set(doc, *component)
        .map(|set| variant_options(doc, set))
        .unwrap_or_default()
        .into_iter()
        .map(|(name, values)| SharedVariantProp { current: Some(current.get(&name).cloned().unwrap_or_default()), name, values })
        .collect();
    let others = instance_prop_list(doc, *component)
        .into_iter()
        .map(|(name, def)| {
            let value = props.get(&name).cloned().unwrap_or_else(|| figcraft_engine::components::prop_default_value(&def));
            SharedProp { name, def, value: Some(value) }
        })
        .collect();
    Some((variants, others))
}

/// The properties every instance in `ids` has, in the first one's order, with the values they share;
/// nothing when any of `ids` isn't an instance.
fn shared_props(doc: &Document, ids: &[NodeId]) -> (Vec<SharedVariantProp>, Vec<SharedProp>) {
    let Some((first, rest)) = ids.split_first() else { return Default::default() };
    let Some((mut variants, mut others)) = own_props(doc, *first) else { return Default::default() };
    for id in rest {
        let Some((own_variants, own_others)) = own_props(doc, *id) else { return Default::default() };
        variants.retain_mut(|shared| {
            let Some(own) = own_variants.iter().find(|o| o.name == shared.name) else { return false };
            shared.values.retain(|v| own.values.contains(v));
            if shared.current != own.current {
                shared.current = None;
            }
            true
        });
        others.retain_mut(|shared| {
            let Some(own) =
                own_others.iter().find(|o| o.name == shared.name && std::mem::discriminant(&o.def) == std::mem::discriminant(&shared.def))
            else {
                return false;
            };
            if shared.value != own.value {
                shared.value = None;
            }
            true
        });
    }
    (variants, others)
}

/// Variant and component property controls for instances `ids`: the properties they share, set on
/// all of them at once. Slots show only for a single instance.
fn instance_props(app: &mut FigApp, ui: &mut Ui, doc: &Document, ids: &[NodeId], comps: &[(NodeId, String)]) {
    let (variants, others) = shared_props(doc, ids);
    let slots = match ids {
        [id] => slots_of(doc, *id),
        _ => Vec::new(),
    };
    // Variant properties.
    for SharedVariantProp { name: k, values: vals, current } in variants {
        row(ui, 32.0, |ui| {
            let boolean = boolean_variant_values(&vals);
            prop_label(ui, &k, if boolean.is_some() { Icon::Eye } else { Icon::ComponentSet });
            let w = ui.available_width().max(60.0);
            // A string variable naming one of the values can choose it.
            crate::variable_ui::bindable(app, ui, ids, &format!("{PROP_BINDING}{k}"), VariableType::String, w, |app, ui| {
                if let Some((on, off)) = boolean {
                    let state = current.as_deref().map(|v| v == on);
                    if variant_toggle(ui, &k, state, on, off) {
                        app.run(
                            "instance.setProperties",
                            json!({"ids": ids, "properties": {k.clone(): if state.unwrap_or(false) { off } else { on }}}),
                        );
                    }
                    return;
                }
                let resp = widgets::dropdown(ui, current.as_deref().unwrap_or(tr("Mixed")), w, None);
                menu_popup(&resp).show(|ui| {
                    for v in &vals {
                        if menu_item(ui, v, "") {
                            app.run("instance.setProperties", json!({"ids": ids, "properties": {k.clone(): v}}));
                            ui.close();
                        }
                    }
                });
            });
        });
    }
    // Boolean, text and instance-swap properties.
    for SharedProp { name: k, def: d, value } in others {
        if matches!(d, PropDef::Slot { .. }) && !slots.iter().any(|(_, name)| *name == k) {
            continue;
        }
        row(ui, 32.0, |ui| {
            prop_label(ui, &k, type_icon(&d));
            let w = ui.available_width().max(60.0);
            // Boolean and text values can come from a boolean or string variable.
            let bind_field = format!("{PROP_BINDING}{k}");
            match d {
                PropDef::Boolean { .. } => {
                    crate::variable_ui::bindable(app, ui, ids, &bind_field, VariableType::Boolean, w, |app, ui| {
                        let state = value.as_ref().map(|v| v.as_bool().unwrap_or(false));
                        if widgets::checkbox_tri(ui, state, "") {
                            app.run("instance.setProperties", json!({"ids": ids, "properties": {k.clone(): !state.unwrap_or(false)}}));
                        }
                    });
                }
                PropDef::Text { .. } => {
                    crate::variable_ui::bindable(app, ui, ids, &bind_field, VariableType::String, w, |app, ui| {
                        let cur = value.as_ref().and_then(Value::as_str).unwrap_or_default().to_string();
                        let placeholder = if value.is_some() { "" } else { tr("Mixed") };
                        if let Some(ns) = widgets::text_field(ui, Id::unique(("iprop", ids, k.as_str())), &cur, w, placeholder)
                            && ns != cur
                        {
                            app.run("instance.setProperties", json!({"ids": ids, "properties": {k.clone(): ns}}));
                        }
                    });
                }
                PropDef::InstanceSwap { preferred, .. } => {
                    let cur = value.as_ref().and_then(figcraft_engine::params::id_of);
                    if let Some(c) = swap_dropdown(ui, doc, cur, value.is_none(), &preferred, comps, w, &k).1 {
                        app.run("instance.setProperties", json!({"ids": ids, "properties": {k.clone(): c.0}}));
                    }
                }
                PropDef::Variant { .. } => {}
                PropDef::Slot { preferred } => {
                    if let Some((slot, _)) = slots.iter().find(|(_, name)| *name == k) {
                        slot_fill(app, ui, doc, *slot, &preferred, comps, w);
                    }
                }
            }
        });
    }
}

/// The dropdown of an instance-swap property showing component `cur`: its menu lists the
/// property's preferred components first (when it has any), then every component in the file. The
/// dropdown, and the component picked (picking the current one picks nothing). Without `cur` it reads
/// "Mixed" when `mixed` (the selected instances swap in different components), else "None". `name`
/// labels it for assistive technology.
pub(crate) fn swap_dropdown(
    ui: &mut Ui,
    doc: &Document,
    cur: Option<NodeId>,
    mixed: bool,
    preferred: &[NodeId],
    comps: &[(NodeId, String)],
    w: f32,
    name: &str,
) -> (egui::Response, Option<NodeId>) {
    let label = match cur.and_then(|c| doc.node(c)) {
        Some(c) => c.name.clone(),
        None if mixed => tr("Mixed").into(),
        None => tr("None").into(),
    };
    let resp = widgets::dropdown(ui, &label, w, Some(Icon::Instance));
    if !name.is_empty() {
        crate::a11y::combo(&resp, name, &label, crate::a11y::menu_open(&resp));
    }
    let groups = || {
        let preferred: Vec<(NodeId, &str)> = preferred.iter().filter_map(|c| doc.node(*c).map(|n| (*c, n.name.as_str()))).collect();
        if preferred.is_empty() {
            vec![(None, all_components(comps))]
        } else {
            vec![(Some(tr("Preferred")), preferred), (Some(tr("All components")), all_components(comps))]
        }
    };
    // Picking the current component picks nothing.
    let picked = component_menu(ui, doc, &resp, 200.0, groups, |c| cur == Some(c)).filter(|c| cur != Some(*c));
    (resp, picked)
}

/// `comps` under their pages' names (they come page by page).
fn by_page<'a>(doc: &'a Document, comps: &'a [(NodeId, String)]) -> CompGroups<'a> {
    let mut groups: CompGroups = Vec::new();
    let mut page = None;
    for (c, name) in comps {
        let pg = doc.page_of(*c);
        if groups.is_empty() || pg != page {
            page = pg;
            groups.push((pg.and_then(|p| doc.node(p)).map(|p| p.name.as_str()), Vec::new()));
        }
        if let Some((_, cs)) = groups.last_mut() {
            cs.push((*c, name.as_str()));
        }
    }
    groups
}

/// `comps` as one group's components.
fn all_components(comps: &[(NodeId, String)]) -> Vec<(NodeId, &str)> {
    comps.iter().map(|(c, n)| (*c, n.as_str())).collect()
}

fn prop_label(ui: &mut Ui, name: &str, icon: Icon) {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(84.0, 20.0), Sense::hover());
    icons::paint(ui.painter(), egui::Rect::from_min_size(egui::pos2(r.min.x, r.center().y - 6.0), vec2(12.0, 12.0)), icon, t.icon_secondary);
    let shown = widgets::elide(ui, name, r.width() - 18.0);
    let g = ui.painter().layout_no_wrap(shown.clone(), crate::theme::regular(11.0), t.text_secondary);
    ui.painter().galley(egui::pos2(r.min.x + 18.0, r.center().y - g.size().y / 2.0), g, t.text_secondary);
    if shown != name {
        resp.on_hover_text(name);
    }
}
