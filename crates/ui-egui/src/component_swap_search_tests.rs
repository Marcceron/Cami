//! The search at the top of an instance's swap property menu, driven through egui headless
//! (#1338): typing filters the components by name, an empty result says so, Escape clears the
//! search and then closes the menu, and Up, Down and Enter pick a match.

use egui::{Event, Key, Modifiers, Pos2};
use figcraft_doc::{NodeId, NodeKind};
use serde_json::json;

use crate::component_swap_default_tests::{centre, click, default_combo, setup, tree};
use crate::layers_drag_tests::Ui;

fn key(u: &mut Ui, key: Key) {
    for pressed in [true, false] {
        u.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }]);
    }
}

fn typed(u: &mut Ui, text: &str) {
    u.frame(vec![Event::Text(text.into())]);
    u.frame(vec![]);
}

/// Whether the menu shows a row or text `name` (one that wasn't on screen, at `before`, before it
/// opened).
fn shown(u: &mut Ui, before: &[Pos2], name: &str) -> bool {
    tree(u).iter().any(|n| n.label().or(n.value()) == Some(name) && n.bounds().is_some() && !before.contains(&centre(n)))
}

fn component(u: &Ui, name: &str) -> NodeId {
    let doc = &u.app.session.ds().unwrap().doc;
    doc.nodes().find(|n| n.name == name && matches!(n.kind, NodeKind::Component { .. })).unwrap().id
}

#[test]
fn the_swap_menu_filters_as_you_type_and_picks_with_the_keyboard() {
    let (mut u, button, _) = setup();
    let r = u.app.session.execute("instance.create", &json!({"component": button.0, "x": 900, "y": 0})).unwrap();
    let inst = r["id"].as_u64().unwrap();
    u.app.session.execute("select.set", &json!({"ids": [inst]})).unwrap();
    let combo = default_combo(&mut u).expect("the instance's Icon property has a dropdown");
    assert_eq!(combo.value(), Some("Heart"));
    let before: Vec<Pos2> = tree(&mut u).iter().filter(|n| n.label().is_some()).map(centre).collect();
    // Open it: the search field has the keyboard, so typing filters straight away.
    click(&mut u, centre(&combo));
    assert!(shown(&mut u, &before, "Glyph 1") && shown(&mut u, &before, "Zebra"));
    typed(&mut u, "zEB");
    assert!(shown(&mut u, &before, "Zebra"), "a match, in any case");
    assert!(!shown(&mut u, &before, "Glyph 1"), "the rest are filtered out");
    typed(&mut u, "x");
    assert!(shown(&mut u, &before, "No matching components"));
    assert!(!shown(&mut u, &before, "Zebra"));
    // Escape clears the search; the menu stays open with everything again, still taking the keyboard.
    key(&mut u, Key::Escape);
    assert!(shown(&mut u, &before, "Glyph 1") && shown(&mut u, &before, "Zebra"));
    // Down twice to the second match, Enter picks it and closes the menu.
    typed(&mut u, "glyph 7");
    key(&mut u, Key::ArrowDown);
    key(&mut u, Key::ArrowDown);
    key(&mut u, Key::Enter);
    let props = u.app.session.execute("component.properties", &json!({"id": inst})).unwrap();
    assert_eq!(props["properties"][0]["value"], json!(component(&u, "Glyph 70").0), "the second of Glyph 7, Glyph 70…");
    assert!(!shown(&mut u, &before, "Glyph 7"), "picking closes the menu");
    // With the search empty, Escape closes the menu.
    let combo = default_combo(&mut u).unwrap();
    click(&mut u, centre(&combo));
    assert!(shown(&mut u, &before, "Glyph 1"));
    key(&mut u, Key::Escape);
    assert!(!shown(&mut u, &before, "Glyph 1"), "closed");
}

#[test]
fn the_swap_menu_browses_nested_folders_and_searches_across_them() {
    let (mut u, button, zebra) = setup();
    let heart = component(&u, "Heart");
    for (id, name) in [(heart, "Icons/Curtains/Wave"), (zebra, "Icons/Arrows/Next")] {
        u.app.session.execute("node.set", &json!({"id": id, "props": {"name": name}})).unwrap();
    }
    let combo = default_combo(&mut u).unwrap();
    click(&mut u, centre(&combo));
    assert!(tree(&mut u).iter().any(|n| n.label() == Some("Icons") && n.role() == egui::accesskit::Role::ListBoxOption), "slash names form a folder");
    let search_focus = u.ctx.memory(|m| m.focused());
    key(&mut u, Key::ArrowDown);
    assert_ne!(u.ctx.memory(|m| m.focused()), search_focus, "arrows move real focus to a row");
    key(&mut u, Key::Enter);
    let folder = tree(&mut u).into_iter().find(|n| n.label() == Some("Curtains")).expect("a nested folder");
    click(&mut u, centre(&folder));
    let wave = tree(&mut u).into_iter().find(|n| n.label() == Some("Wave")).expect("the leaf has a short label");
    assert_eq!(wave.is_selected(), Some(true), "the current component is selected");
    let manager = u.ctx.tex_manager();
    assert!(
        manager.read().allocated().any(|(_, meta)| meta.name == format!("asset-thumb-{}", heart.0)),
        "the visible component has a rendered preview"
    );
    // Search stays global, even when browsing another folder; the whole path disambiguates a hit.
    typed(&mut u, "arrows/next");
    let next = tree(&mut u)
        .into_iter()
        .find(|n| n.label() == Some("Icons/Arrows/Next") && n.role() == egui::accesskit::Role::ListBoxOption)
        .expect("search finds a sibling folder's component");
    click(&mut u, centre(&next));
    let props = u.app.session.execute("component.properties", &json!({"id": button})).unwrap();
    assert_eq!(props["properties"][0]["default"], json!(zebra.0));
}

#[test]
fn preferred_components_use_previews_and_stay_open_while_toggling() {
    let (mut u, button, zebra) = setup();
    let heart = component(&u, "Heart");
    u.app.session.execute("node.set", &json!({"id": zebra, "props": {"name": "Icons/Zebra"}})).unwrap();
    default_combo(&mut u).expect("the property editor opens");
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let preferred = tree(&mut u)
        .into_iter()
        .find(|n| n.role() == egui::accesskit::Role::ComboBox && n.label() == Some("Preferred components"))
        .expect("preferred picker");
    click(&mut u, centre(&preferred));
    typed(&mut u, "heart");
    let option = |u: &mut Ui, name: &str| {
        let nodes = tree(u);
        nodes
            .iter()
            .find(|n| n.role() == egui::accesskit::Role::ListBoxOption && n.label() == Some(name))
            .cloned()
            .unwrap_or_else(|| panic!("component option {name}: {:?}", nodes.iter().filter_map(|n| n.label().or(n.value())).collect::<Vec<_>>()))
    };
    let row = option(&mut u, "Heart");
    assert!(u.ctx.tex_manager().read().allocated().any(|(_, meta)| meta.name == format!("asset-thumb-{}", heart.0)), "real component preview");
    click(&mut u, centre(&row));
    assert_eq!(option(&mut u, "Heart").is_selected(), Some(true), "selection stays visible");
    let row = option(&mut u, "Heart");
    click(&mut u, centre(&row));
    assert_eq!(option(&mut u, "Heart").is_selected(), Some(false), "click again deselects without closing");
    key(&mut u, Key::Escape);
    let folder = option(&mut u, "Icons");
    click(&mut u, centre(&folder));
    let zebra_row = option(&mut u, "Zebra");
    click(&mut u, centre(&zebra_row));
    let props = u.app.session.execute("component.properties", &json!({"id": button})).unwrap();
    assert_eq!(props["properties"][0]["preferred"], json!([zebra.0]));
}
