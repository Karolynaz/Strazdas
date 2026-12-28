//! The macOS window buttons (the "traffic lights") of the app's other windows. eframe centres the
//! main window's in the bar the app draws; it has no such call for the windows it opens later.

use egui::Context;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWindow, NSWindowButton, NSWindowStyleMask};

/// Centre the buttons of every window of the app that draws its own bar, `height` egui points tall,
/// the first one `margin` from the window's edge. AppKit puts them back whenever it lays the window
/// out again (a resize), so each window asks in every frame. The main window's are in place already.
pub(crate) fn place(ctx: &Context, height: f32, margin: f32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let zoom = f64::from(ctx.zoom_factor());
    for window in NSApplication::sharedApplication(mtm).windows() {
        let mask = window.styleMask();
        // In full screen the buttons are in a window of the system's own.
        if mask.contains(NSWindowStyleMask::FullSizeContentView) && !mask.contains(NSWindowStyleMask::FullScreen) {
            let _ = place_in(&window, f64::from(height) * zoom / 2.0, f64::from(margin) * zoom);
        }
    }
}

/// `centre` below the window's top and `margin` from its edge, in the window's own points. None when
/// the window has no such buttons.
fn place_in(window: &NSWindow, centre: f64, margin: f64) -> Option<()> {
    let close = window.standardWindowButton(NSWindowButton::CloseButton).filter(|b| !b.isHidden())?;
    let top = window.frame().size.height;
    // From the window's top to the button's middle; window coordinates count up from the bottom.
    let below_top = |b: &objc2_app_kit::NSButton| {
        let r = b.convertRect_toView(b.bounds(), None);
        (top - r.origin.y - r.size.height / 2.0, r.origin.x)
    };
    let (now, x) = below_top(&close);
    if (now - centre).abs() < 0.5 {
        return Some(());
    }
    // Inside AppKit's own title bar, as a button outside it gets no clicks.
    let bar = top - window.contentLayoutRect().size.height;
    let half = close.bounds().size.height / 2.0;
    let down = centre.min(bar - half).max(half) - now;
    if down.abs() < 0.5 {
        return Some(());
    }
    for kind in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        let button = window.standardWindowButton(kind)?;
        let mut origin = button.frame().origin;
        origin.x += margin - x;
        origin.y -= down;
        button.setFrameOrigin(origin);
        // The view it is in may count down from its top instead.
        if (below_top(&button).0 - now - down).abs() > 0.5 {
            origin.y += 2.0 * down;
            button.setFrameOrigin(origin);
        }
    }
    Some(())
}
