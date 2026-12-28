//! The Mac window's navigation bar and the modes its toolbar leaves out.

use egui::{Pos2, Rect, vec2};
use figcraft_engine::Session;
use serde_json::json;

use crate::export_preview_tests::labelled;
use crate::layers_drag_tests::Ui;

fn mac() -> Ui {
    let mut u = Ui::new(Session::new());
    u.screen = vec2(1440.0, 900.0);
    u.app.ui.title_bar = crate::TitleBar::Inset;
    u.app.ui.home = false;
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u
}

fn at(u: &mut Ui, words: &str) -> Pos2 {
    let shown = labelled(u);
    shown.iter().find(|(text, _)| text == words).unwrap_or_else(|| panic!("no {words:?} in {shown:?}")).1
}

/// The accessible bounds of the toolbar button whose name starts with `name`.
fn tool(u: &mut Ui, name: &str) -> Option<Rect> {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let nodes = u.frame_output(vec![]).platform_output.accesskit_update?.nodes;
    let b = nodes.iter().find(|(_, n)| n.label().is_some_and(|l| l.starts_with(name)) && n.toggled().is_some())?.1.bounds()?;
    Some(Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32)))
}

#[test]
fn help_ends_the_navigation_bar() {
    let mut u = mac();
    let (file, variables, help) = (at(&mut u, "File"), at(&mut u, "Variables"), at(&mut u, "Help"));
    assert!((file.x - help.x).abs() < 1.0 && help.y > variables.y && help.y > 800.0, "{file:?} {variables:?} {help:?}");
    let shown: Vec<String> = labelled(&mut u).into_iter().map(|(text, _)| text).collect();
    assert!(!shown.contains(&"?".to_string()), "not on the canvas as well");
    assert!(!shown.contains(&"Icons".to_string()), "icons are in Resources");
}

#[test]
fn a_hidden_mode_shows_only_while_it_is_in_use() {
    let mut u = mac();
    assert!(tool(&mut u, "Inspect").is_some() && tool(&mut u, "Animation").is_some());
    let wide = crate::toolbar::bar_width(&u.app);
    for cmd in ["pref.hideInspectMode", "pref.hideAnimationMode", "pref.hidePrototypeMode"] {
        u.app.run(cmd, json!({"on": true}));
    }
    assert!(tool(&mut u, "Inspect").is_none() && tool(&mut u, "Animation").is_none());
    assert!(crate::toolbar::bar_width(&u.app) < wide, "the toolbar takes less room");
    // A shortcut still opens it, and the switcher then shows where you are.
    u.app.ui.right_tab = crate::RightTab::Inspect;
    assert!(tool(&mut u, "Inspect").is_some() && tool(&mut u, "Design").is_some());
}
