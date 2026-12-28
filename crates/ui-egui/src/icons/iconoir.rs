//! The macOS icon set: Iconoir 7.12.2 (MIT, `iconoir/`) and our own drawings on its 24-unit grid
//! (`strazdas/`). Every glyph is an outline drawn with one line weight; each is parsed once and tinted
//! with the current UI ink.
use super::{Color32, Icon, Painter, Rect};
use figcraft_geom::{BezPath, kurbo};
use resvg::usvg::{
    self,
    tiny_skia_path::{PathSegment, Point},
};
use std::sync::Arc;

fn svg(icon: Icon) -> &'static str {
    match icon {
        Icon::Move => include_str!("strazdas/move.svg"),
        Icon::SelectColor => include_str!("iconoir/color-filter.svg"),
        Icon::Scale => include_str!("strazdas/scale.svg"),
        Icon::FitContents => include_str!("iconoir/scale-frame-reduce.svg"),
        Icon::Hand => include_str!("iconoir/drag-hand-gesture.svg"),
        Icon::Frame => include_str!("strazdas/frame.svg"),
        Icon::Section => include_str!("strazdas/section.svg"),
        Icon::Slice => include_str!("strazdas/slice.svg"),
        Icon::Rectangle => include_str!("strazdas/square.svg"),
        Icon::Line => include_str!("strazdas/line.svg"),
        Icon::Arrow => include_str!("iconoir/arrow-up-right.svg"),
        Icon::Ellipse => include_str!("strazdas/ellipse.svg"),
        Icon::Polygon => include_str!("iconoir/pentagon.svg"),
        Icon::Star => include_str!("iconoir/star.svg"),
        Icon::Image => include_str!("strazdas/image.svg"),
        Icon::Video => include_str!("iconoir/media-video.svg"),
        Icon::Pen => include_str!("strazdas/pen.svg"),
        Icon::Pencil => include_str!("iconoir/edit-pencil.svg"),
        Icon::Text => include_str!("strazdas/text.svg"),
        Icon::TextOnPath => include_str!("strazdas/text-on-path.svg"),
        Icon::Comment => include_str!("strazdas/comment.svg"),
        Icon::Actions => include_str!("strazdas/actions.svg"),
        Icon::Chevron => include_str!("iconoir/nav-arrow-down.svg"),
        Icon::ChevronRight => include_str!("iconoir/nav-arrow-right.svg"),
        Icon::ChevronLeft => include_str!("iconoir/nav-arrow-left.svg"),
        Icon::ChevronUp => include_str!("iconoir/nav-arrow-up.svg"),
        Icon::Plus => include_str!("iconoir/plus.svg"),
        Icon::Minus => include_str!("iconoir/minus.svg"),
        Icon::Eye => include_str!("iconoir/eye.svg"),
        Icon::EyeOff => include_str!("iconoir/eye-closed.svg"),
        Icon::Lock => include_str!("iconoir/lock.svg"),
        Icon::Unlock => include_str!("iconoir/lock-slash.svg"),
        Icon::Component => include_str!("strazdas/component.svg"),
        Icon::Instance => include_str!("iconoir/keyframe.svg"),
        Icon::ComponentSet => include_str!("iconoir/keyframes-couple.svg"),
        Icon::Group => include_str!("strazdas/group.svg"),
        Icon::Vector => include_str!("iconoir/select-edge-3d.svg"),
        Icon::Bend => include_str!("iconoir/ease-curve-control-points.svg"),
        Icon::PaintBucket => include_str!("iconoir/fill-color.svg"),
        Icon::Lasso => include_str!("strazdas/lasso.svg"),
        Icon::Cut => include_str!("iconoir/scissor.svg"),
        Icon::Crop => include_str!("iconoir/crop.svg"),
        Icon::Boolean => include_str!("iconoir/union.svg"),
        Icon::Page => include_str!("strazdas/page.svg"),
        Icon::Check => include_str!("iconoir/check.svg"),
        Icon::Close => include_str!("iconoir/xmark.svg"),
        Icon::WinMinimize => include_str!("iconoir/minus.svg"),
        Icon::WinMaximize => include_str!("iconoir/square.svg"),
        Icon::WinRestore => include_str!("iconoir/copy.svg"),
        Icon::Search => include_str!("iconoir/search.svg"),
        Icon::Grid => include_str!("iconoir/view-grid.svg"),
        Icon::AlignLeft => include_str!("iconoir/align-left-box.svg"),
        Icon::AlignHCenter => include_str!("iconoir/align-horizontal-centers.svg"),
        Icon::AlignRight => include_str!("iconoir/align-right-box.svg"),
        Icon::AlignTop => include_str!("iconoir/align-top-box.svg"),
        Icon::AlignVCenter => include_str!("iconoir/align-vertical-centers.svg"),
        Icon::AlignBottom => include_str!("iconoir/align-bottom-box.svg"),
        Icon::DistributeH => include_str!("iconoir/align-horizontal-spacing.svg"),
        Icon::DistributeV => include_str!("iconoir/align-vertical-spacing.svg"),
        Icon::Rotate => include_str!("iconoir/refresh.svg"),
        Icon::FlipH => include_str!("strazdas/flip-h.svg"),
        Icon::FlipV => include_str!("strazdas/flip-v.svg"),
        Icon::CornerRadius => include_str!("iconoir/radius.svg"),
        Icon::CornerSmoothing => include_str!("iconoir/curve-array.svg"),
        Icon::CornerTopLeft => include_str!("iconoir/border-tl.svg"),
        Icon::CornerTopRight => include_str!("iconoir/border-tr.svg"),
        Icon::CornerBottomRight => include_str!("iconoir/border-br.svg"),
        Icon::CornerBottomLeft => include_str!("iconoir/border-bl.svg"),
        Icon::Angle => include_str!("iconoir/angle-tool.svg"),
        Icon::IndependentCorners => include_str!("iconoir/border-out.svg"),
        Icon::IndependentPadding => include_str!("iconoir/border-inner.svg"),
        Icon::LinkOn => include_str!("iconoir/link.svg"),
        Icon::LinkOff => include_str!("iconoir/link-slash.svg"),
        Icon::LayoutH => include_str!("iconoir/align-horizontal-spacing.svg"),
        Icon::LayoutV => include_str!("iconoir/align-vertical-spacing.svg"),
        Icon::LayoutWrap => include_str!("iconoir/wrap-text.svg"),
        Icon::LayoutGrid => include_str!("iconoir/view-grid.svg"),
        Icon::AutoLayout => include_str!("iconoir/frame-plus-in.svg"),
        Icon::ClipContent => include_str!("iconoir/frame-select.svg"),
        Icon::Effects => include_str!("iconoir/magic-wand.svg"),
        Icon::Styles => include_str!("iconoir/palette.svg"),
        Icon::Menu => include_str!("iconoir/menu.svg"),
        Icon::Play => include_str!("strazdas/play.svg"),
        Icon::Home => include_str!("strazdas/home.svg"),
        Icon::Bell => include_str!("iconoir/bell.svg"),
        Icon::Panels => include_str!("iconoir/sidebar-collapse.svg"),
        Icon::Help => include_str!("iconoir/help-circle.svg"),
        Icon::Dots => include_str!("iconoir/more-horiz.svg"),
        Icon::Mask => include_str!("iconoir/mask-square.svg"),
        Icon::TextAlignLeft => include_str!("iconoir/align-left.svg"),
        Icon::TextAlignCenter => include_str!("iconoir/align-center.svg"),
        Icon::TextAlignRight => include_str!("iconoir/align-right.svg"),
        Icon::TextAlignJustify => include_str!("iconoir/align-justify.svg"),
        Icon::TextTop => include_str!("iconoir/comp-align-top.svg"),
        Icon::TextMiddle => include_str!("iconoir/position-align.svg"),
        Icon::TextBottom => include_str!("iconoir/comp-align-bottom.svg"),
        Icon::Eyedropper => include_str!("iconoir/color-picker.svg"),
        Icon::Code => include_str!("iconoir/code.svg"),
        Icon::Assets => include_str!("iconoir/grid-plus.svg"),
        Icon::Library => include_str!("iconoir/book-stack.svg"),
        Icon::Layers => include_str!("iconoir/multiple-pages.svg"),
        Icon::Opacity => include_str!("iconoir/droplet-half.svg"),
        Icon::Blend => include_str!("iconoir/color-filter.svg"),
        Icon::Export => include_str!("iconoir/upload.svg"),
        Icon::StrokeIcon => include_str!("iconoir/linear.svg"),
        Icon::Fill => include_str!("iconoir/fill-color.svg"),
        Icon::GradientLinear => include_str!("strazdas/gradient-linear.svg"),
        Icon::GradientRadial => include_str!("strazdas/gradient-radial.svg"),
        Icon::GradientAngular => include_str!("strazdas/gradient-angular.svg"),
        Icon::GradientDiamond => include_str!("strazdas/gradient-diamond.svg"),
        Icon::Sun => include_str!("iconoir/sun-light.svg"),
        Icon::Moon => include_str!("strazdas/moon.svg"),
        Icon::Undo => include_str!("iconoir/undo.svg"),
        Icon::Redo => include_str!("iconoir/redo.svg"),
        Icon::Union => include_str!("iconoir/union.svg"),
        Icon::Subtract => include_str!("iconoir/union-alt.svg"),
        Icon::Intersect => include_str!("iconoir/intersect.svg"),
        Icon::Exclude => include_str!("iconoir/exclude.svg"),
        Icon::Hug => include_str!("iconoir/scale-frame-reduce.svg"),
        Icon::FillContainer => include_str!("iconoir/scale-frame-enlarge.svg"),
        Icon::Fixed => include_str!("iconoir/lock.svg"),
        Icon::PaddingH => include_str!("iconoir/border-inner.svg"),
        Icon::PaddingV => include_str!("iconoir/border-out.svg"),
        Icon::PaddingTop => include_str!("iconoir/border-top.svg"),
        Icon::PaddingRight => include_str!("iconoir/border-right.svg"),
        Icon::PaddingBottom => include_str!("iconoir/border-bottom.svg"),
        Icon::PaddingLeft => include_str!("iconoir/border-left.svg"),
        Icon::Gap => include_str!("iconoir/align-horizontal-spacing.svg"),
        Icon::Reset => include_str!("iconoir/refresh.svg"),
        Icon::Detach => include_str!("iconoir/link-xmark.svg"),
        Icon::VariableBraces => include_str!("iconoir/code-brackets.svg"),
        Icon::Variable => include_str!("iconoir/x-square.svg"),
        Icon::Clock => include_str!("iconoir/clock.svg"),
        Icon::Branch => include_str!("iconoir/git-branch.svg"),
        Icon::Eraser => include_str!("iconoir/erase.svg"),
        Icon::VariableWidth => include_str!("iconoir/ease-curve-control-points.svg"),
        Icon::ShapeBuilder => include_str!("iconoir/combine.svg"),
        Icon::ShapeBuilderRemove => include_str!("iconoir/exclude.svg"),
        Icon::Swap => include_str!("strazdas/swap.svg"),
        Icon::Link => include_str!("iconoir/link.svg"),
        Icon::Prototype => include_str!("strazdas/prototype.svg"),
        Icon::Preview => include_str!("strazdas/play.svg"),
        Icon::Section2 => include_str!("iconoir/frame-alt-empty.svg"),
        Icon::Logo => include_str!("iconoir/frame.svg"),
        Icon::AbsolutePosition => include_str!("iconoir/position-align.svg"),
        Icon::Slot => include_str!("iconoir/square-dashed.svg"),
        Icon::Adjust => include_str!("strazdas/sliders.svg"),
        Icon::ViewList => include_str!("iconoir/list.svg"),
        Icon::ViewGrid => include_str!("iconoir/view-grid.svg"),
        Icon::Reaction => include_str!("iconoir/emoji.svg"),
        Icon::DragHandle => include_str!("iconoir/dots-grid-3x3.svg"),
        Icon::ArcStart => include_str!("iconoir/arc-3d.svg"),
        Icon::ArcSweep => include_str!("iconoir/angle-tool.svg"),
        Icon::ArcRatio => include_str!("iconoir/radius.svg"),
        Icon::GamutWarning => include_str!("iconoir/warning-triangle.svg"),
        Icon::Online => include_str!("iconoir/globe.svg"),
        Icon::LiveShared => include_str!("iconoir/network.svg"),
        Icon::LiveDisconnected => include_str!("iconoir/wifi-off.svg"),
        Icon::LivePrivate => include_str!("iconoir/lock-square.svg"),
        Icon::PenNib => include_str!("strazdas/pen.svg"),
        Icon::Board => include_str!("strazdas/sticky.svg"),
        Icon::Templates => include_str!("strazdas/templates.svg"),
        Icon::Table => include_str!("iconoir/table.svg"),
        Icon::AddRow => include_str!("iconoir/plus-square.svg"),
        Icon::RemoveRow => include_str!("iconoir/minus-square.svg"),
        Icon::AddColumn => include_str!("iconoir/plus-square-dashed.svg"),
        Icon::RemoveColumn => include_str!("iconoir/minus-square-dashed.svg"),
        Icon::Marker => include_str!("strazdas/marker.svg"),
        Icon::Highlighter => include_str!("strazdas/highlighter.svg"),
        Icon::Connector => include_str!("iconoir/arrow-up-right.svg"),
        Icon::CurvedConnector => include_str!("iconoir/path-arrow.svg"),
        Icon::Shapes => include_str!("strazdas/shapes.svg"),
        Icon::Stamp => include_str!("strazdas/stamp.svg"),
        Icon::Tape => include_str!("strazdas/tape.svg"),
        Icon::MindMap => include_str!("iconoir/network.svg"),
        Icon::Timer => include_str!("iconoir/timer.svg"),
        Icon::Pause => include_str!("iconoir/pause.svg"),
        Icon::Vote => include_str!("iconoir/thumbs-up.svg"),
        Icon::Sound => include_str!("iconoir/sound-high.svg"),
        Icon::SoundOff => include_str!("iconoir/sound-off.svg"),
        Icon::Measure => include_str!("iconoir/ruler.svg"),
        Icon::Annotate => include_str!("iconoir/edit.svg"),
        Icon::PopOut => include_str!("iconoir/open-in-window.svg"),
        Icon::PopIn => include_str!("iconoir/collapse.svg"),
        Icon::Folder => include_str!("iconoir/folder.svg"),
        Icon::FolderPlus => include_str!("iconoir/folder-plus.svg"),
        Icon::Agent => include_str!("strazdas/agent.svg"),
        Icon::Brush => include_str!("strazdas/brush.svg"),
        Icon::Bandage => include_str!("strazdas/bandage.svg"),
        Icon::Healing => include_str!("strazdas/healing.svg"),
        Icon::Droplet => include_str!("strazdas/drop.svg"),
        Icon::Sharpen => include_str!("strazdas/sharpen.svg"),
        Icon::ObjectSelect => include_str!("strazdas/object-select.svg"),
        Icon::Copy => include_str!("iconoir/copy.svg"),
        Icon::Paste => include_str!("strazdas/paste.svg"),
        Icon::Trash => include_str!("strazdas/trash.svg"),
        Icon::ToFront => include_str!("strazdas/to-front.svg"),
        Icon::ToBack => include_str!("strazdas/to-back.svg"),
        Icon::StarFilled => include_str!("iconoir/solid-star.svg"),
    }
}

/// The box a glyph is drawn in, and how far (in its units) a curve may be from its outline.
const GRID: f32 = 24.;
const TOLERANCE: f64 = 0.04;

/// One run of a glyph, on its grid.
struct Part {
    points: Vec<(f32, f32)>,
    closed: bool,
    filled: bool,
}

fn flatten(path: &BezPath, filled: bool, out: &mut Vec<Part>) {
    let start = out.len();
    kurbo::flatten(path.iter(), TOLERANCE, |el| match el {
        kurbo::PathEl::MoveTo(p) => out.push(Part { points: vec![(p.x as f32, p.y as f32)], closed: false, filled }),
        kurbo::PathEl::LineTo(p) => {
            if let Some(part) = out.last_mut() {
                part.points.push((p.x as f32, p.y as f32));
            }
        }
        kurbo::PathEl::ClosePath => {
            if let Some(part) = out.last_mut() {
                part.closed = true;
                // A closed line joins its own ends: a repeated first point would add a corner.
                if part.points.len() > 2 && part.points.first() == part.points.last() {
                    part.points.pop();
                }
            }
        }
        _ => {}
    });
    let fresh = out.split_off(start);
    out.extend(fresh.into_iter().filter(|part| part.points.len() >= 2));
}

fn outlines(group: &usvg::Group, out: &mut Vec<Part>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => outlines(g, out),
            usvg::Node::Path(p) => {
                let map = |mut q: Point| {
                    p.abs_transform().map_point(&mut q);
                    (f64::from(q.x), f64::from(q.y))
                };
                let mut path = BezPath::new();
                for seg in p.data().segments() {
                    match seg {
                        PathSegment::MoveTo(a) => path.move_to(map(a)),
                        PathSegment::LineTo(a) => path.line_to(map(a)),
                        PathSegment::QuadTo(a, b) => path.quad_to(map(a), map(b)),
                        PathSegment::CubicTo(a, b, c) => path.curve_to(map(a), map(b), map(c)),
                        PathSegment::Close => path.close_path(),
                    }
                }
                if p.fill().is_some() {
                    flatten(&path, true, out);
                }
                if p.stroke().is_some() {
                    flatten(&path, false, out);
                }
            }
            _ => {}
        }
    }
}

fn parse(icon: Icon) -> Option<Vec<Part>> {
    let tree = usvg::Tree::from_str(svg(icon), &Default::default()).ok()?;
    let mut parts = Vec::new();
    outlines(tree.root(), &mut parts);
    (!parts.is_empty()).then_some(parts)
}

/// The line weight in points of a glyph `side` points wide: the same hairline at every size the
/// controls use, in proportion only for the large marks on cards.
fn weight(side: f32) -> f32 {
    (side / 20.).max(1.)
}

pub(super) fn paint(p: &Painter, r: Rect, icon: Icon, color: Color32) -> Option<()> {
    if !p.is_visible() || !p.clip_rect().intersects(r) {
        return Some(());
    }
    let id = egui::Id::unique(("iconoir", icon));
    let parts = match p.ctx().data(|d| d.get_temp::<Arc<Vec<Part>>>(id)) {
        Some(v) => v,
        None => {
            let parts = Arc::new(parse(icon)?);
            p.ctx().data_mut(|d| d.insert_temp(id, parts.clone()));
            parts
        }
    };
    let side = r.width().min(r.height());
    let runs = parts.iter().map(|part| (part.points.as_slice(), part.closed, part.filled));
    super::draw::paint_runs(p, r, GRID, runs, color, weight(side));
    Some(())
}

/// Tools side by side are one set only while their lines are equally heavy, whatever their size.
#[test]
fn controls_share_one_line_weight() {
    let at = |side: f32, icon: Icon| {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            paint(ui.painter(), Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(side)), icon, Color32::WHITE).unwrap();
        });
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|c| match c.shape {
                egui::Shape::Path(p) => Some(p.stroke.width),
                egui::Shape::LineSegment { stroke, .. } => Some(stroke.width),
                _ => None,
            })
            .filter(|w| *w > 0.)
            .collect::<Vec<_>>()
    };
    let reference = at(16., Icon::Rectangle)[0];
    for icon in [Icon::Move, Icon::Pen, Icon::Text, Icon::Actions, Icon::Comment, Icon::Home, Icon::Bell, Icon::Code] {
        for side in [12., 16., 18., 20.] {
            let widths = at(side, icon);
            assert!(!widths.is_empty() && widths.iter().all(|w| (w - reference).abs() < 0.01), "{icon:?} at {side}: {widths:?}");
        }
    }
}

#[test]
fn all_mac_glyphs_render() {
    let ctx = egui::Context::default();
    for &icon in Icon::ALL {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            paint(ui.painter(), Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(18.)), icon, Color32::WHITE).unwrap();
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty(), "{icon:?}");
    }
}
