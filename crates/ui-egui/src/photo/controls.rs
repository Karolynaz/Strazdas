use super::{Editor, TOOLS, Tool};
use crate::i18n::tr_noop;
use crate::{
    a11y::{self, Tip},
    i18n::{tr, trf},
    icons::{self, Icon},
    right,
    theme::{self, Tokens},
    widgets,
};
use egui::{Align, Align2, Layout, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, vec2};

/// The toolbar marks' size: the design toolbar's.
const GLYPH: f32 = 18.;

impl Editor {
    pub(super) fn layer_header(&mut self, ui: &mut Ui, t: Tokens) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr("Layers")).font(theme::semibold(15.)));
            ui.label(egui::RichText::new(self.stack.layers.len().to_string()).color(t.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::button(ui, Icon::Plus, 28., false, tr("New layer")).clicked() && self.apply_crop() {
                    self.add(false);
                }
            });
        });
    }
    pub(super) fn layer_row(&mut self, ui: &mut Ui, i: usize) {
        let t = Tokens::get(ui.ctx());
        let l = &self.stack.layers[i];
        let active = i == self.stack.active;
        let label = if l.opacity_mask.is_some() { trf("{name} · Mask", &[("name", &l.name)]) } else { l.name.clone() };
        let hint = trf(if l.visible { "Hide {name}" } else { "Show {name}" }, &[("name", &l.name)]);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36. + theme::density(ui) * 4.), Sense::hover());
        let (main, eye) = r.split_left_right_at_x(r.right() - 32.);
        let resp = ui.interact(main, ui.scope_id().with(("layer", i)), Sense::click_and_drag()).tip(&label);
        a11y::toggle(&resp, &label, active);
        if active || resp.hovered() {
            ui.painter().rect_filled(r, theme::CONTROL_RADIUS as f32, if active { t.selected_row } else { t.hover });
        }
        let color = if active {
            t.accent_text
        } else if l.visible {
            t.text
        } else {
            t.text_secondary
        };
        let glyph = Rect::from_center_size(r.left_center() + vec2(17., 0.), Vec2::splat(16.));
        icons::paint(
            ui.painter(),
            glyph,
            if l.opacity_mask.is_some() {
                Icon::Mask
            } else if i == 0 {
                Icon::Image
            } else {
                Icon::Layers
            },
            color,
        );
        if l.locked {
            icons::paint(ui.painter(), Rect::from_center_size(main.right_center() - vec2(10., 0.), Vec2::splat(14.)), Icon::Lock, color);
        }
        let text = widgets::elide(ui, &label, main.width() - 58.);
        ui.painter().text(
            r.left_center() + vec2(34., 0.),
            Align2::LEFT_CENTER,
            text,
            if active { theme::semibold(12.) } else { theme::regular(12.) },
            color,
        );
        if resp.clicked() || resp.drag_started() {
            self.stack.active = i;
            self.last_end = None;
        }
        if resp.double_clicked() {
            self.rename = Some((i, l.name.clone()));
        }
        if resp.drag_started() {
            self.dragging_layer = Some(i);
        }
        if let Some(from) = self.dragging_layer
            && ui.rect_contains_pointer(r)
            && from != i
        {
            let y = if from < i { r.top() } else { r.bottom() };
            ui.painter().hline(r.x_range(), y, Stroke::new(2., t.accent_text));
        }
        let visible = l.visible;
        let toggle = ui.interact(eye, ui.scope_id().with(("eye", i)), Sense::click()).tip(&hint);
        a11y::toggle(&toggle, &hint, visible);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(eye.center(), Vec2::splat(16.)),
            if visible { Icon::Eye } else { Icon::EyeOff },
            if toggle.hovered() { t.accent_text } else { t.icon_secondary },
        );
        if let Some(from) = self.dragging_layer
            && ui.rect_contains_pointer(r)
            && ui.input(|k| k.pointer.primary_released())
        {
            self.move_layer(from, i);
            self.dragging_layer = None;
        }
        if toggle.clicked() {
            self.record(tr_noop("Layer visibility"));
            self.stack.layers[i].visible = !visible;
        }
    }
    pub(super) fn toolbar(&mut self, ui: &mut Ui, bar: Rect, t: Tokens) {
        let r = Rect::from_center_size(bar.center(), vec2(bar.width().min(518.), 48.));
        theme::glass(ui.painter(), r, &t, true);
        let tools = r.shrink(7.);
        let mut strip = ui.new_child(UiBuilder::new().max_rect(tools).layout(Layout::top_down(Align::Min)));
        if self.before {
            strip.disable();
        }
        a11y::container(&strip, egui::accesskit::Role::Toolbar, tr("Image tools"));
        egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut strip, |ui| {
            let (line, _) = ui.allocate_exact_size(vec2(504., 34.), Sense::hover());
            let mut row = ui.new_child(UiBuilder::new().max_rect(line).layout(Layout::left_to_right(Align::Center)));
            row.spacing_mut().item_spacing = vec2(3., 0.);
            for (tool, icon, name, _) in TOOLS {
                if tool == Tool::Healing {
                    self.tool_group(&mut row, t, Tool::Healing, Tool::retouch, tr("Retouch tools"));
                }
                if tool.retouch() || matches!(tool, Tool::Quick | Tool::Wand) {
                    continue;
                }
                if tool == Tool::Polygon {
                    self.tool_group(
                        &mut row,
                        t,
                        Tool::Polygon,
                        |x| matches!(x, Tool::Polygon | Tool::Quick | Tool::Wand),
                        tr("More selection tools"),
                    );
                    continue;
                }
                if tool == Tool::Lasso {
                    if tool_button(&mut row, t, Icon::Scale, false, tr("Transform")).clicked() {
                        self.start_transform();
                    }
                    row.separator();
                }
                if tool == Tool::Brush {
                    row.separator();
                }
                let active = self.tool == tool;
                let refused = self.refused.as_deref().filter(|_| tool == Tool::Crop);
                let button = row.add_enabled_ui(refused.is_none(), |ui| tool_button(ui, t, icon, active, tr(name))).inner;
                if button.on_disabled_hover_text(refused.unwrap_or_default()).clicked() {
                    self.choose(tool);
                }
            }
            row.separator();
            if tool_button(&mut row, t, Icon::Undo, false, tr("Undo")).clicked() {
                self.history(false);
            }
            if tool_button(&mut row, t, Icon::Redo, false, tr("Redo")).clicked() {
                self.history(true);
            }
        });
    }
    /// The button of the tools `of` picks out, showing the one in use (at first `shown`): a click
    /// takes it, a secondary click or the context menu's keys lists the others.
    fn tool_group(&mut self, ui: &mut Ui, t: Tokens, shown: Tool, of: impl Fn(Tool) -> bool, name: &str) {
        let id = egui::Id::unique("photo-tool-group").with(name);
        let current = of(self.tool);
        let last = if current { self.tool } else { ui.data(|d| d.get_temp(id)).unwrap_or(shown) };
        ui.data_mut(|d| d.insert_temp(id, last));
        let Some(&(tool, icon, label, _)) = TOOLS.iter().find(|x| x.0 == last) else { return };
        let (resp, c) = cell(ui, t, current, tr(label), Some(tr("Right-click for more options")));
        icons::paint(ui.painter(), Rect::from_center_size(resp.rect.center(), Vec2::splat(GLYPH)), icon, c);
        let keys = resp.has_focus().then(|| a11y::binding_pressed(ui.ctx(), &["view.contextMenu"])).flatten();
        if let Some((_, key, m)) = keys {
            ui.input_mut(|i| i.consume_key(m, key));
        }
        let mut choice = resp.clicked().then_some(tool);
        let open = right::context_popup_or_keys(&resp, keys.is_some())
            .show(|ui| {
                for (tool, icon, label, _) in TOOLS.into_iter().filter(|x| of(x.0)) {
                    if right::menu_icon_item(ui, Some(icon), Some(tool == self.tool), tr(label), "") {
                        choice = Some(tool);
                        ui.close();
                    }
                }
            })
            .is_some();
        a11y::tool_menu(&resp, tr(label), current, open, name);
        if let Some(tool) = choice {
            self.choose(tool);
        }
    }
    pub(super) fn discard_dialog(&mut self, ui: &Ui, t: Tokens) -> bool {
        let mut discard = false;
        let modal = theme::modal(ui.ctx(), egui::Id::unique("photo-discard"), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 64.).clamp(220., 340.));
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            ui.label(egui::RichText::new(tr("Discard image edits?")).font(theme::semibold(16.)));
            let lost = if self.applied {
                tr("Changes made since you last saved will be lost.")
            } else {
                tr("Changes made since you opened Edit will be lost.")
            };
            ui.label(egui::RichText::new(lost).font(theme::regular(12.)).color(t.text_secondary));
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                discard = theme::destructive_button(ui, tr("Discard changes")).clicked();
                ui.with_layout(Layout::right_to_left(Align::Center).with_main_wrap(true), |ui| {
                    if widgets::dialog_button(ui, tr("Keep editing"), true, true).clicked() {
                        self.confirming = false;
                    }
                });
            });
        });
        if modal.should_close() {
            self.confirming = false;
        }
        discard
    }
}

/// A toolbar button's highlight, and the ink for its mark; `hint` is its tooltip's second line.
fn cell(ui: &mut Ui, t: Tokens, active: bool, name: &str, hint: Option<&str>) -> (egui::Response, egui::Color32) {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
    let resp = resp.on_hover_ui(|ui| {
        ui.label(name);
        if let Some(hint) = hint {
            ui.label(egui::RichText::new(hint).color(t.text_secondary));
        }
    });
    let fade = theme::hover(ui, &resp);
    let selected = if ui.style().animation_time > 0. {
        ui.ctx().animate_bool_with_time(resp.id.with("active-tool"), active, 0.12)
    } else {
        u8::from(active) as f32
    };
    if active || fade > 0. || selected > 0. {
        let fill = if active {
            t.accent
        } else if selected > 0. {
            t.selected_row.gamma_multiply(selected)
        } else {
            t.hover.gamma_multiply(fade)
        };
        ui.painter().rect_filled(r.shrink(1. - selected), theme::CONTROL_RADIUS as f32, fill);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(1.), 9., Stroke::new(1.5, t.focus), egui::StrokeKind::Outside);
    }
    (resp, if active { t.accent_on } else { t.icon })
}

fn tool_button(ui: &mut Ui, t: Tokens, icon: Icon, active: bool, name: &str) -> egui::Response {
    let (resp, c) = cell(ui, t, active, name, None);
    if matches!(icon, Icon::Undo | Icon::Redo | Icon::Scale) {
        a11y::button(&resp, name);
    } else {
        a11y::toggle(&resp, name, active);
    }
    icons::paint(ui.painter(), Rect::from_center_size(resp.rect.center(), Vec2::splat(GLYPH)), icon, c);
    resp
}
