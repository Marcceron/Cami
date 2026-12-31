//! Phosphor Light 2.1.1 glyph mapping for the separately packaged edition.
//! Glyph names and Unicode points are from the upstream Light stylesheet (MIT).

use egui::{Color32, FontFamily, FontId, Painter, Rect};

use super::Icon;

pub(crate) fn family() -> FontFamily {
    FontFamily::Name("phosphor-light".into())
}

pub(super) fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) -> bool {
    // Unbranded hosts retain the vector artwork for their generic controls.
    if crate::appearance::assets().phosphor.is_none() && !matches!(icon, Icon::Variable) {
        return false;
    }
    let Some(glyph) = glyph(icon) else { return false };
    symbol(painter, rect, glyph, color, false)
}

pub(crate) fn symbol(painter: &Painter, rect: Rect, glyph: char, color: Color32, filled: bool) -> bool {
    let family = if filled { FontFamily::Name("phosphor-fill".into()) } else { family() };
    if !painter.fonts(|fonts| fonts.definitions().families.contains_key(&family)) {
        return false;
    }
    let font = FontId::new(rect.width().min(rect.height()) * 0.91, family);
    let galley = painter.layout_no_wrap(glyph.to_string(), font, color);
    painter.galley(rect.center() - galley.mesh_bounds.center().to_vec2(), galley, color);
    true
}

/// Size the ink, not the font's em square. Phosphor glyphs have different side bearings.
pub(crate) fn header(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    if let Some(ch) = glyph(icon)
        && header_symbol(p, rect, ch, color, false)
    {
        return;
    }
    super::paint(p, Rect::from_center_size(rect.center(), egui::Vec2::splat(20.)), icon, color);
}

pub(crate) fn header_symbol(p: &Painter, rect: Rect, ch: char, color: Color32, filled: bool) -> bool {
    let face = if filled { FontFamily::Name("phosphor-fill".into()) } else { family() };
    if !p.fonts(|fonts| fonts.definitions().families.contains_key(&face)) {
        return false;
    }
    let at = |size| p.layout_no_wrap(ch.to_string(), FontId::new(size, face.clone()), color);
    let probe = at(20.);
    let extent = probe.mesh_bounds.size().max_elem();
    if extent <= 0. || !extent.is_finite() {
        return false;
    }
    let glyph = at((20. * 15. / extent).clamp(14., 28.));
    p.galley(rect.center() - glyph.mesh_bounds.center().to_vec2(), glyph, color);
    true
}

fn glyph(icon: Icon) -> Option<char> {
    Some(match icon {
        Icon::Move => '\u{e1dc}',                     // cursor
        Icon::SelectColor => '\u{e69a}',              // selection
        Icon::Scale => '\u{e0a2}',                    // arrows-out
        Icon::FitContents => '\u{e09e}',              // arrows-in-simple
        Icon::Hand => '\u{e298}',                     // hand
        Icon::Frame => '\u{e2a2}',                    // hash
        Icon::Section | Icon::Section2 => '\u{e24a}', // folder
        Icon::Slice => '\u{e636}',                    // knife
        Icon::Rectangle => '\u{e3f0}',                // rectangle
        Icon::Line => '\u{e6d2}',                     // line-segment
        Icon::Arrow => '\u{e092}',                    // arrow-up-right
        Icon::Ellipse => '\u{e18a}',                  // circle
        Icon::Polygon => '\u{e6d0}',                  // polygon
        Icon::Star => '\u{e46a}',                     // star
        Icon::Image => '\u{e2ca}',                    // image
        Icon::Video => '\u{e740}',                    // video
        Icon::Pen => '\u{e3ac}',                      // pen-nib
        Icon::Pencil => '\u{e3b4}',                   // pencil-simple
        Icon::Text => '\u{e48a}',                     // text-t
        Icon::TextOnPath => '\u{e6ee}',               // text-aa
        Icon::Comment => '\u{e168}',                  // chat-circle
        Icon::Actions => '\u{e2de}',                  // lightning
        Icon::Chevron => '\u{e136}',                  // caret-down
        Icon::ChevronRight => '\u{e13a}',             // caret-right
        Icon::ChevronLeft => '\u{e138}',              // caret-left
        Icon::ChevronUp => '\u{e13c}',                // caret-up
        Icon::Plus => '\u{e3d4}',                     // plus
        Icon::Minus => '\u{e32a}',                    // minus
        Icon::Eye => '\u{e220}',                      // eye
        Icon::EyeOff => '\u{e224}',                   // eye-slash
        Icon::Lock => '\u{e2fa}',                     // lock
        Icon::Unlock => '\u{e306}',                   // lock-open
        Icon::Instance => '\u{e1ec}',                 // diamond
        Icon::Component => '\u{e1ec}',                // diamond
        Icon::ComponentSet => '\u{e8f4}',             // diamonds-four
        Icon::Group => '\u{e746}',                    // selection-all
        Icon::Vector => '\u{ee64}',                   // vector-two
        Icon::Bend => '\u{eb00}',                     // bezier-curve
        Icon::PaintBucket => '\u{e392}',              // paint-bucket
        Icon::Lasso => '\u{edc6}',                    // lasso
        Icon::Cut => '\u{eae0}',                      // scissors
        Icon::Crop => '\u{e1d4}',                     // crop
        Icon::Boolean => '\u{e2d2}',                  // intersect
        Icon::Page => '\u{e230}',                     // file
        Icon::Check => '\u{e182}',                    // check
        Icon::Close => '\u{e4f6}',                    // x
        Icon::WinMinimize => '\u{e32a}',              // minus
        Icon::WinMaximize => '\u{e45e}',              // square
        Icon::WinRestore => '\u{e464}',               // squares-four
        Icon::Search => '\u{e30c}',                   // magnifying-glass
        Icon::Grid => '\u{e296}',                     // grid-four
        Icon::AlignLeft => '\u{eaee}',                // align-left-simple
        Icon::AlignHCenter => '\u{eb0e}',             // align-center-horizontal-simple
        Icon::AlignRight => '\u{eb12}',               // align-right-simple
        Icon::AlignTop => '\u{eb14}',                 // align-top-simple
        Icon::AlignVCenter => '\u{eb10}',             // align-center-vertical-simple
        Icon::AlignBottom => '\u{eb0c}',              // align-bottom-simple
        Icon::DistributeH => '\u{e546}',              // columns
        Icon::DistributeV => '\u{e5a2}',              // rows
        Icon::Rotate => '\u{e036}',                   // arrow-clockwise
        Icon::FlipH => '\u{e0a0}',                    // arrows-left-right
        Icon::FlipV => '\u{e098}',                    // arrows-down-up
        Icon::Angle => '\u{e7bc}',                    // angle
        Icon::IndependentCorners => '\u{e1d0}',       // corners-out
        Icon::IndependentPadding => '\u{e626}',       // frame-corners
        Icon::LinkOn => '\u{e2e2}',                   // link
        Icon::LinkOff => '\u{e2e8}',                  // link-simple-break
        Icon::LayoutH => '\u{e546}',                  // columns
        Icon::LayoutV => '\u{e5a2}',                  // rows
        Icon::LayoutWrap => '\u{e094}',               // arrows-clockwise
        Icon::LayoutGrid => '\u{e296}',               // grid-four
        Icon::AutoLayout => '\u{e69c}',               // selection-plus
        Icon::ClipContent => '\u{e1d4}',              // crop
        Icon::Effects => '\u{e6a2}',                  // sparkle
        Icon::Menu => '\u{e2f0}',                     // list
        Icon::Play => '\u{e3d0}',                     // play
        Icon::Home => '\u{e2c2}',                     // house
        Icon::Bell => '\u{e0ce}',                     // bell
        Icon::Panels => '\u{ec24}',                   // sidebar-simple
        Icon::Help => '\u{e3e8}',                     // question
        Icon::Dots => '\u{e1fe}',                     // dots-three
        Icon::Mask => '\u{e18c}',                     // circle-half
        Icon::TextAlignLeft => '\u{e484}',            // text-align-left
        Icon::TextAlignCenter => '\u{e480}',          // text-align-center
        Icon::TextAlignRight => '\u{e486}',           // text-align-right
        Icon::TextAlignJustify => '\u{e482}',         // text-align-justify
        Icon::TextTop => '\u{eb14}',                  // align-top-simple
        Icon::TextMiddle => '\u{eb10}',               // align-center-vertical-simple
        Icon::TextBottom => '\u{eb0c}',               // align-bottom-simple
        Icon::Eyedropper => '\u{e568}',               // eyedropper
        Icon::Code => '\u{e1bc}',                     // code
        Icon::Assets => '\u{ec5e}',                   // shapes
        Icon::Library => '\u{e0e6}',                  // book-open
        Icon::Layers => '\u{e466}',                   // stack
        Icon::Opacity => '\u{e566}',                  // drop-half
        Icon::Blend => '\u{e194}',                    // circles-three-plus
        Icon::Export => '\u{eaf0}',                   // export
        Icon::StrokeIcon => '\u{e462}',               // square-half
        Icon::Fill => '\u{e392}',                     // paint-bucket
        Icon::GradientLinear => '\u{eb42}',           // gradient
        Icon::GradientRadial => '\u{e18e}',           // circle-half-tilt
        Icon::GradientAngular => '\u{e18c}',          // circle-half
        Icon::GradientDiamond => '\u{e1ec}',          // diamond
        Icon::Sun => '\u{e472}',                      // sun
        Icon::Moon => '\u{e330}',                     // moon
        Icon::Undo => '\u{e038}',                     // arrow-counter-clockwise
        Icon::Redo => '\u{e036}',                     // arrow-clockwise
        Icon::Union => '\u{e87e}',                    // unite
        Icon::Subtract => '\u{ebd6}',                 // subtract
        Icon::Intersect => '\u{e2d2}',                // intersect
        Icon::Exclude => '\u{e882}',                  // exclude
        Icon::Hug => '\u{e530}',                      // arrows-in-line-horizontal
        Icon::FillContainer => '\u{e534}',            // arrows-out-line-horizontal
        Icon::Fixed => '\u{e308}',                    // lock-simple
        Icon::PaddingH => '\u{eb0e}',                 // align-center-horizontal-simple
        Icon::PaddingV => '\u{eb10}',                 // align-center-vertical-simple
        Icon::Gap => '\u{e534}',                      // arrows-out-line-horizontal
        Icon::Reset => '\u{e038}',                    // arrow-counter-clockwise
        Icon::Detach => '\u{e2e4}',                   // link-break
        Icon::Clock => '\u{e19a}',                    // clock
        Icon::Branch => '\u{e278}',                   // git-branch
        Icon::Eraser => '\u{e21e}',                   // eraser
        Icon::VariableWidth => '\u{ea9a}',            // wave-sine
        Icon::ShapeBuilder => '\u{e69c}',             // selection-plus
        Icon::ShapeBuilderRemove => '\u{e69e}',       // selection-slash
        Icon::Swap => '\u{e83c}',                     // swap
        Icon::Link => '\u{e2e6}',                     // link-simple
        Icon::Prototype => '\u{e6ec}',                // flow-arrow
        Icon::Preview => '\u{e3d2}',                  // play-circle
        Icon::AbsolutePosition => '\u{e3e2}',         // push-pin
        Icon::Slot => '\u{e69c}',                     // selection-plus
        Icon::Adjust => '\u{e432}',                   // sliders
        Icon::ViewList => '\u{e2f2}',                 // list-bullets
        Icon::ViewGrid => '\u{e464}',                 // squares-four
        Icon::Reaction => '\u{e436}',                 // smiley
        Icon::DragHandle => '\u{eae2}',               // dots-six-vertical
        Icon::GamutWarning => '\u{e4e0}',             // warning
        Icon::Online => '\u{e288}',                   // globe
        Icon::LiveShared => '\u{e0f2}',               // broadcast
        Icon::LiveDisconnected => '\u{e4f2}',         // wifi-slash
        Icon::LivePrivate => '\u{e2fe}',              // lock-key
        Icon::PenNib => '\u{e3ac}',                   // pen-nib
        Icon::Templates => '\u{e6d6}',                // layout
        Icon::Table => '\u{e476}',                    // table
        Icon::AddRow => '\u{e59e}',                   // rows-plus-bottom
        Icon::RemoveRow => '\u{e5a2}',                // rows
        Icon::AddColumn => '\u{e542}',                // columns-plus-right
        Icon::RemoveColumn => '\u{e546}',             // columns
        Icon::Marker => '\u{e640}',                   // marker-circle
        Icon::Highlighter => '\u{ec76}',              // highlighter
        Icon::Connector => '\u{e6d4}',                // line-segments
        Icon::CurvedConnector => '\u{eb00}',          // bezier-curve
        Icon::Shapes => '\u{ec5e}',                   // shapes
        Icon::Stamp => '\u{ea48}',                    // stamp
        Icon::MindMap => '\u{eb58}',                  // graph
        Icon::Timer => '\u{e492}',                    // timer
        Icon::Pause => '\u{e39e}',                    // pause
        Icon::Vote => '\u{e186}',                     // check-square
        Icon::Measure => '\u{e6b8}',                  // ruler
        Icon::Annotate => '\u{e34c}',                 // note-pencil
        Icon::PopOut => '\u{e5de}',                   // arrow-square-out
        Icon::PopIn => '\u{e5dc}',                    // arrow-square-in
        Icon::Styles => '\u{e6c8}',                   // palette
        Icon::Variable => '\u{e5b8}',                 // swatches
        Icon::Board => '\u{e34a}',                    // note-blank
        _ => return None,
    })
}
