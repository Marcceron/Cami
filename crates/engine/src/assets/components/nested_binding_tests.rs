use serde_json::json;

use super::rebase_instance;
use super::tests::{button, copy_of, ex, fill, idv, node};
use crate::{NodeId, Session};

fn bound_shape_in_button() -> (Session, NodeId, NodeId, NodeId, NodeId) {
    let mut s = Session::new();
    let (_, shape, button, nested) = button(&mut s);
    ex(&mut s, "variable.createCollection", json!({"name": "T"}));
    ex(&mut s, "variable.create", json!({"collection": "T", "name": "ink", "type": "color", "value": "#111111"}));
    let inner = copy_of(&s, nested, shape);
    ex(&mut s, "variable.bind", json!({"ids": [inner.0], "field": "fill", "variable": "ink"}));
    assert!(node(&s, inner).overrides.contains("fills"));
    (s, shape, button, nested, inner)
}

#[test]
fn relinking_an_instance_keeps_a_binding_its_main_lacks_as_an_override() {
    let (mut s, shape, button, nested, inner) = bound_shape_in_button();
    let doc = s.ds_mut().unwrap().doc_mut();
    doc.get_mut(inner).unwrap().overrides.clear();
    rebase_instance(doc, nested);
    assert!(node(&s, inner).overrides.contains("fills"), "the same colour from a variable the main doesn't bind");
    ex(&mut s, "node.set", json!({"id": shape, "props": {"fill": "#FF0000"}}));
    assert_eq!(fill(&s, inner), "111111", "an edit of the icon's main leaves the bound colour");
    let placed = idv(&ex(&mut s, "instance.create", json!({"component": button, "x": 400, "y": 400})));
    let copy = copy_of(&s, placed, inner);
    assert_eq!(node(&s, copy).bound.values().collect::<Vec<_>>(), [&node(&s, inner).bound["fill"]]);
}

#[test]
fn hiding_and_showing_a_bound_fill_keeps_its_override() {
    let (mut s, _, _, _, inner) = bound_shape_in_button();
    ex(&mut s, "fill.set", json!({"ids": [inner.0], "index": 0, "visible": false}));
    ex(&mut s, "fill.set", json!({"ids": [inner.0], "index": 0, "visible": true}));
    let n = node(&s, inner);
    assert!(n.bound.contains_key("fill"));
    assert!(n.overrides.contains("fills"), "the binding still differs from the main's");
}

#[test]
fn a_top_level_instance_s_own_resizing_binding_is_not_an_override() {
    let mut s = Session::new();
    let (_, _, button, _) = button(&mut s);
    let placed = idv(&ex(&mut s, "instance.create", json!({"component": button, "x": 400, "y": 400})));
    let doc = s.ds_mut().unwrap().doc_mut();
    doc.get_mut(placed).unwrap().bound.insert("minWidth".into(), "VariableID:1:1".into());
    rebase_instance(doc, placed);
    assert!(!node(&s, placed).overrides.contains("resizing"), "a top-level instance's resizing is its own");
}

#[test]
fn deeply_nested_labels_inherit_the_context_override_when_placed_in_a_frame() {
    use super::tests::chars;
    let mut s = Session::new();
    let f = idv(&ex(&mut s, "frame.create", json!({"width": 100, "height": 40, "name": "Button"})));
    let label = idv(&ex(&mut s, "text.create", json!({"parent": f, "text": "Default", "props": {"name": "Label"}})));
    let button = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    ex(&mut s, "component.addProperty", json!({"id": button, "name": "Title", "type": "text", "default": "Default", "layer": label}));
    let f = idv(&ex(&mut s, "frame.create", json!({"width": 200, "height": 80, "name": "Field"})));
    let nested = idv(&ex(&mut s, "instance.create", json!({"component": button, "parent": f})));
    let context = copy_of(&s, nested, label);
    ex(&mut s, "node.set", json!({"id": context, "props": {"characters": "Custom label"}}));
    assert!(node(&s, context).overrides.contains("characters"));
    let field = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    let f = idv(&ex(&mut s, "frame.create", json!({"width": 300, "height": 160, "name": "Panel"})));
    let field_copy = idv(&ex(&mut s, "instance.create", json!({"component": field, "parent": f})));
    let inherited = copy_of(&s, field_copy, context);
    assert_eq!(chars(&s, inherited), "Custom label");
    let panel = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    let placed = idv(&ex(&mut s, "instance.create", json!({"component": panel, "x": 500})));
    let copy = copy_of(&s, placed, inherited);
    assert_eq!(chars(&s, copy), "Custom label", "a property default must not cross an intermediate text override");
    assert!(!node(&s, copy).overrides.contains("characters"), "the label is inherited rather than frozen locally");
    let frame = idv(&ex(&mut s, "frame.create", json!({"width": 400, "height": 500})));
    ex(&mut s, "node.reparent", json!({"ids": [placed], "parent": frame}));
    assert_eq!(chars(&s, copy), "Custom label");
    ex(&mut s, "node.set", json!({"id": context, "props": {"characters": "Updated label"}}));
    assert_eq!(chars(&s, copy), "Updated label", "updates still travel through every containing component");
}
