//! Native Mac Preferences keeps the category strip fixed while each page scrolls independently.
use super::{FigApp, Tokens, regular, semibold, tr, tr_noop};
use crate::{
    a11y,
    icons::{self, Icon},
};
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(super) enum Page {
    #[default]
    General,
    Appearance,
    Editing,
    Canvas,
    Workspace,
    Sharing,
}

const TABS: [(Page, Icon, &str); 6] = [
    (Page::General, Icon::Adjust, tr_noop("General")),
    (Page::Appearance, Icon::Sun, tr_noop("Appearance")),
    (Page::Editing, Icon::Pencil, tr_noop("Editing")),
    (Page::Canvas, Icon::Grid, tr_noop("Canvas")),
    (Page::Workspace, Icon::Panels, tr_noop("Workspace")),
    (Page::Sharing, Icon::Link, tr_noop("Sharing")),
];

/// Align controls where the dialog is wide enough for a separate label column.
pub(crate) fn field_label(ui: &mut Ui, label: &str) {
    if cfg!(target_os = "macos") && ui.available_width() >= 410. {
        ui.allocate_ui_with_layout(vec2(148., 24.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(148.);
            ui.label(egui::RichText::new(label).font(semibold(12.)));
        });
    } else {
        ui.label(label);
    }
}

/// The smallest and largest the window can be dragged to in the app window `screen`, with its title
/// and padding.
fn limits(screen: Rect) -> (egui::Vec2, egui::Vec2) {
    let max = (screen.size() - vec2(40., 32.)).max(vec2(270., 140.));
    (vec2(440., 300.).min(max), max)
}

/// The window: it moves by its title and resizes from its edges, and keeps both when it is opened
/// again. It opens centred, pinned at its top-left corner so that dragging one edge leaves the
/// opposite one in place.
pub(super) fn window(ctx: &egui::Context) -> egui::Window<'static> {
    let screen = ctx.content_rect();
    let (min, max) = limits(screen);
    let size = vec2(580., 510.).clamp(min, max);
    super::floating(tr("Preferences"), ctx)
        .resizable(true)
        .default_size(size)
        .min_size(min)
        .max_size(max)
        .default_pos((screen.center() - size / 2.).max(screen.min))
}

pub(super) fn show(app: &mut FigApp, ui: &mut Ui) {
    let screen = ui.ctx().content_rect();
    // What the window was dragged to, less its title and padding.
    let size = ui.available_size();
    ui.set_min_size(size);
    let w = size.x;
    let id = ui.scope_id().with("settings-page");
    let mut page = ui.data(|d| d.get_temp::<Page>(id)).unwrap_or_default();
    let t = Tokens::get(ui.ctx());
    let compact = w < 450. || screen.height() < 390.;
    let start = ui.cursor().min.y;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let width = (w - 15.) / 6.;
        let mut focus = None;
        for i in 0..TABS.len() {
            if ui.memory(|m| m.has_focus(id.with(i))) {
                let delta = ui.input_mut(|input| {
                    if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                        1
                    } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                        -1
                    } else {
                        0
                    }
                });
                if delta != 0 {
                    let step = if ui.style().right_to_left { -delta } else { delta };
                    let next = (i as i32 + step).rem_euclid(TABS.len() as i32) as usize;
                    page = TABS[next].0;
                    focus = Some(next);
                }
                break;
            }
        }
        for (i, (key, icon, name)) in TABS.into_iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(width, if compact { 34. } else { 56. }), Sense::hover());
            let resp = ui.interact(r, id.with(i), Sense::click()).on_hover_text(tr(name));
            if resp.clicked() || focus == Some(i) {
                page = key;
                resp.request_focus();
            }
            let active = page == key;
            a11y::tab(&resp, tr(name), active);
            let ink = if active { t.accent_text } else { t.text_secondary };
            let bg = if active { t.selected_row } else { crate::theme::hover_fill(ui, &resp, t.panel, t.hover) };
            ui.painter().rect_filled(r, 10., bg);
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 10., Stroke::new(1.5, t.focus), StrokeKind::Inside);
            }
            let center = r.center() - vec2(0., if compact { 0. } else { 9. });
            icons::paint(ui.painter(), Rect::from_center_size(center, vec2(21., 21.)), icon, ink);
            if !compact {
                let label = crate::widgets::elide(ui, tr(name), width - 4.);
                ui.painter().text(r.center() + vec2(0., 13.), Align2::CENTER_CENTER, label, regular(11.), ink);
            }
            if active {
                ui.painter().rect_filled(Rect::from_center_size(r.center_bottom() - vec2(0., 1.), vec2(16., 2.)), 1., ink);
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, page));
    ui.add_space(5.);
    // As wide as the lines between the groups of a page, which leave its scroll bar room.
    ui.scope(|ui| {
        ui.set_max_width((w - 14.).max(1.));
        ui.separator();
    });
    let h = (size.y - (ui.cursor().min.y - start)).max(48.);
    egui::ScrollArea::vertical().id_salt(page).max_height(h).auto_shrink([false, false]).show(ui, |ui| {
        ui.push_id(page, |ui| {
            ui.set_width((w - 14.).max(1.));
            ui.spacing_mut().item_spacing.y = 7.;
            ui.add_space(4.);
            let label = TABS.iter().find(|x| x.0 == page).map_or("", |x| x.2);
            ui.label(egui::RichText::new(tr(label)).font(semibold(14.)));
            ui.add_space(4.);
            super::settings_body(app, ui, Some(page));
        });
    });
}

pub(super) fn appearance(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        field_label(ui, tr("Theme"));
        for (name, cmd) in [(tr_noop("Light"), "view.themeLight"), (tr_noop("Dark"), "view.themeDark"), (tr_noop("System"), "view.themeSystem")] {
            let on = app.session.prefs.theme.eq_ignore_ascii_case(name);
            let (r, resp) = ui.allocate_exact_size(vec2(70., 62.), Sense::click());
            a11y::radio(&resp, tr(name), on);
            let card = Rect::from_min_size(r.min + vec2(2., 2.), vec2(66., 39.));
            for dark in [false, true] {
                if (dark && name == "Light") || (!dark && name == "Dark") {
                    continue;
                }
                let mut clip = card;
                if name == "System" {
                    if dark {
                        clip.min.x = card.center().x;
                    } else {
                        clip.max.x = card.center().x;
                    }
                }
                let p = ui.painter().with_clip_rect(clip);
                let palette = if dark { Tokens::dark() } else { Tokens::light() };
                p.rect_filled(card, 7., palette.tab_bar);
                let inner = card.shrink(5.);
                p.rect_filled(inner, 4., palette.panel);
                for i in 0..3 {
                    let y = inner.top() + 6. + i as f32 * 6.;
                    p.line_segment(
                        [pos2(inner.left() + 5., y), pos2(inner.left() + 15., y)],
                        Stroke::new(2., if i == 0 { t.accent } else { palette.border_strong }),
                    );
                }
                p.rect_filled(Rect::from_min_max(inner.min + vec2(20., 4.), inner.max - vec2(4., 4.)), 3., t.accent.gamma_multiply(0.42));
            }
            if on || resp.has_focus() || resp.hovered() {
                ui.painter().rect_stroke(card.expand(1.), 8., Stroke::new(if on { 2. } else { 1. }, t.focus), StrokeKind::Outside);
            }
            ui.painter().text(
                r.center_bottom(),
                Align2::CENTER_BOTTOM,
                tr(name),
                if on { semibold(12.) } else { regular(12.) },
                if on { t.accent_text } else { t.text },
            );
            if resp.clicked() {
                app.run(cmd, serde_json::json!({}));
            }
        }
    });
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use crate::layers_drag_tests::Ui;
    use egui::{Event, Key, accesskit::Role, pos2, vec2};
    use figcraft_engine::Session;

    #[test]
    fn mac_preferences_tabs_stay_reachable_and_switch_by_keyboard() {
        for size in [vec2(1024., 760.), vec2(490., 370.)] {
            let mut u = Ui::new(Session::new());
            u.screen = size;
            u.app.ui.title_bar = crate::TitleBar::Inset;
            u.app.ui.preferences = true;
            u.ctx.enable_accesskit();
            for _ in 0..5 {
                u.frame(vec![]);
            }
            let nodes = |u: &mut Ui| u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
            for (_, _, name) in super::TABS {
                let tree = nodes(&mut u);
                let node = tree.iter().find(|(_, n)| n.role() == Role::Tab && n.label() == Some(name)).expect("category tab");
                let r = node.1.bounds().unwrap();
                assert!(r.x0 >= 0. && r.x1 <= size.x as f64 && r.y0 >= 0. && r.y1 <= size.y as f64, "{name}: {r:?}");
                let pt = pos2(((r.x0 + r.x1) / 2.) as f32, ((r.y0 + r.y1) / 2.) as f32);
                u.button(pt, true);
                u.button(pt, false);
                u.frame(vec![]);
                assert!(
                    nodes(&mut u).iter().any(|(_, n)| n.role() == Role::Tab && n.label() == Some(name) && n.is_selected() == Some(true)),
                    "{name}"
                );
            }
            u.frame(vec![Event::Key { key: Key::ArrowRight, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
            assert!(nodes(&mut u).iter().any(|(_, n)| n.role() == Role::Tab && n.label() == Some("General") && n.is_selected() == Some(true)));
        }
    }

    /// No page asks for more width than the window has, which would widen it under the pointer.
    #[test]
    fn mac_preferences_keeps_its_size_on_every_page() {
        for screen in [vec2(1200., 900.), vec2(480., 700.)] {
            let mut u = Ui::new(Session::new());
            u.screen = screen;
            u.app.ui.title_bar = crate::TitleBar::Inset;
            u.app.ui.preferences = true;
            u.ctx.enable_accesskit();
            (0..6).for_each(|_| u.frame(vec![]));
            let rect = |u: &Ui| u.ctx.memory(|m| m.area_rect(egui::Id::unique(Some(crate::i18n::tr("Preferences"))))).expect("Preferences is open");
            let opened = rect(&u);
            for (_, _, name) in super::TABS {
                let tree = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
                let tab =
                    tree.iter().find(|(_, n)| n.role() == Role::Tab && n.label() == Some(name)).and_then(|(_, n)| n.bounds()).expect("category tab");
                let at = pos2(((tab.x0 + tab.x1) / 2.) as f32, ((tab.y0 + tab.y1) / 2.) as f32);
                u.button(at, true);
                u.button(at, false);
                (0..6).for_each(|_| u.frame(vec![]));
                let now = rect(&u);
                assert!((now.size() - opened.size()).length() < 1., "{name} on {screen:?}: {opened:?} -> {now:?}");
            }
        }
    }

    #[test]
    fn mac_preferences_moves_by_its_title_and_resizes_from_its_corner() {
        let mut u = Ui::new(Session::new());
        u.screen = vec2(1200., 900.);
        u.app.ui.title_bar = crate::TitleBar::Inset;
        u.app.ui.preferences = true;
        let settle = |u: &mut Ui| (0..6).for_each(|_| u.frame(vec![]));
        settle(&mut u);
        let rect = |u: &Ui| u.ctx.memory(|m| m.area_rect(egui::Id::unique(Some(crate::i18n::tr("Preferences"))))).expect("Preferences is open");
        let near = |a: egui::Vec2, b: egui::Vec2| (a - b).length() < 3.;
        let drag = |u: &mut Ui, from: egui::Pos2, by: egui::Vec2| {
            // A hand stops on the way: frames without movement in between must not end the drag.
            u.button(from, true);
            u.frame(vec![]);
            for k in 1..=4 {
                u.frame(vec![Event::PointerMoved(from + by * (k as f32 / 4.))]);
                (0..5).for_each(|_| u.frame(vec![]));
            }
            u.button(from + by, false);
            settle(u);
        };
        let opened = rect(&u);
        assert!(near(opened.center().to_vec2(), u.screen / 2.), "opens centred: {opened:?}");

        let by = vec2(-120., -90.);
        drag(&mut u, opened.min + vec2(60., 28.), by);
        let moved = rect(&u);
        assert!(near(moved.min - opened.min, by) && near(moved.size(), opened.size()), "{opened:?} -> {moved:?}");

        let by = vec2(150., 130.);
        drag(&mut u, moved.max, by);
        let grown = rect(&u);
        assert!(near(grown.min.to_vec2(), moved.min.to_vec2()) && near(grown.size() - moved.size(), by), "{moved:?} -> {grown:?}");

        // Closed and opened again: where and as large as it was left.
        u.app.ui.preferences = false;
        settle(&mut u);
        u.app.ui.preferences = true;
        settle(&mut u);
        assert!(near(rect(&u).min.to_vec2(), grown.min.to_vec2()) && near(rect(&u).size(), grown.size()), "{grown:?} -> {:?}", rect(&u));

        // A smaller app window still holds all of it.
        u.screen = vec2(490., 370.);
        settle(&mut u);
        assert!(egui::Rect::from_min_size(pos2(0., 0.), u.screen).contains_rect(rect(&u)), "{:?}", rect(&u));
    }
}
