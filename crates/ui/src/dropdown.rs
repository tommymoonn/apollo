//! Compact, keyboard-operable dropdown for a fixed set of choices.
use std::{cell::Cell, rc::Rc};

use gpui::{
    Anchor, Anchored, Axis, Bounds, Context, Div, ElementId, EventEmitter, FocusHandle, Pixels,
    Point, Render, Role, SharedString, Stateful, Window, anchored, deferred, div, point,
    prelude::*, rgba,
};

use super::{
    components::{self, ActionState, Button, IconRole, Tone},
    design::{METRICS as M, Palette, TextRole, inset_radius_px, radius_px, ui_px},
};

/// Places a popup beneath its trigger. The owner keeps the open state, dismissal and focus.
#[derive(Clone, Default)]
pub struct PopupAnchor(Rc<Cell<Option<Bounds<Pixels>>>>);

impl PopupAnchor {
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }

    /// Outside-click dismissal must ignore the trigger, which toggles the popup itself.
    pub fn contains(&self, position: Point<Pixels>) -> bool {
        self.bounds()
            .is_some_and(|bounds| bounds.contains(&position))
    }

    /// Records the trigger's bounds and repositions an open popup when they change.
    pub fn track(&self, trigger: Stateful<Div>, open: bool) -> Div {
        let bounds = Rc::clone(&self.0);
        div()
            .relative()
            .flex_shrink_0()
            .child(trigger)
            .on_children_prepainted(move |children, window, cx| {
                if let Some(trigger_bounds) = children.first().copied() {
                    let previous = bounds.replace(Some(trigger_bounds));
                    if open && previous != Some(trigger_bounds) {
                        window.defer(cx, |window, _| window.refresh());
                    }
                }
            })
    }
}

/// Fade in `panel` below `target`, aligned with the edge of the given bottom corner.
pub fn popup_below(
    target: Bounds<Pixels>,
    corner: Anchor,
    panel: Stateful<Div>,
    entry_id: &'static str,
) -> Anchored {
    anchored()
        .anchor(corner.other_side_along(Axis::Vertical))
        .attach(target, corner)
        .offset(point(ui_px(0.), ui_px(M.tight)))
        .child(components::fade_in(
            panel,
            entry_id,
            super::design::effective_motion().detail_ms,
            0.25,
        ))
}

pub fn menu_panel(id: &'static str, palette: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .p(ui_px(M.tight))
        .rounded(radius_px())
        .border(ui_px(M.rule))
        .border_color(rgba(palette.border()))
        .bg(rgba(palette.popover))
        .occlude()
}

pub(crate) fn menu_option(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    highlighted: bool,
    palette: Palette,
    text_offset: Pixels,
) -> Stateful<Div> {
    let label = label.into();
    let selected_fill = if selected {
        palette.choice_fill(true)
    } else {
        palette.pressed()
    };
    let hover = if selected {
        selected_fill
    } else {
        palette.hover()
    };
    TextRole::Control.apply(
        div()
            .id(id)
            .role(Role::ListBoxOption)
            .aria_label(label.clone())
            .aria_selected(selected)
            .w_full()
            .flex()
            .items_center()
            .px(ui_px(M.compact - M.rule))
            .py(ui_px(M.tight - M.rule))
            .border(ui_px(M.rule))
            .border_color(rgba(0))
            .rounded(inset_radius_px(M.tight + M.rule))
            .bg(rgba(if selected || highlighted {
                selected_fill
            } else {
                0
            }))
            .text_color(rgba(palette.foreground))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |style| style.bg(rgba(hover)))
            .active(move |style| style.bg(rgba(selected_fill)))
            .focus_visible(move |style| style.border_color(rgba(palette.foreground)))
            .child(
                div()
                    .relative()
                    .top(text_offset)
                    .min_w_0()
                    .truncate()
                    .child(label),
            ),
    )
}

/// The consuming form owns the selected value; this event requests a change.
pub struct Selected(pub usize);

pub struct Dropdown {
    name: &'static str,
    labels: &'static [&'static str],
    selected: usize,
    enabled: bool,
    palette: Palette,
    open: bool,
    focus: FocusHandle,
    options: Vec<FocusHandle>,
    option_hints: Vec<Option<&'static str>>,
    anchor: PopupAnchor,
}

impl EventEmitter<Selected> for Dropdown {}

impl Dropdown {
    pub fn new(
        name: &'static str,
        labels: &'static [&'static str],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        assert!(selected < labels.len());
        Self {
            name,
            labels,
            selected,
            enabled: true,
            palette: Palette::DARK,
            open: false,
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
            option_hints: vec![None; labels.len()],
            options: labels.iter().map(|_| cx.focus_handle()).collect(),
            anchor: PopupAnchor::default(),
        }
    }

    pub fn set_option_hint(
        &mut self,
        index: usize,
        reason: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if self.option_hints[index] != reason {
            self.option_hints[index] = reason;
            cx.notify();
        }
    }

    pub fn sync(
        &mut self,
        selected: usize,
        enabled: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) {
        if self.selected == selected && self.enabled == enabled && self.palette == palette {
            return;
        }
        self.selected = selected;
        self.enabled = enabled;
        self.palette = palette;
        if !enabled {
            self.open = false;
        }
        cx.notify();
    }

    /// A parent route may retire the menu without restoring focus to a hidden trigger.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.notify();
        }
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        if self.open {
            self.dismiss(window, cx);
        } else {
            self.open = true;
            window.focus(&self.options[self.selected], cx);
            cx.notify();
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled || !self.open || index >= self.labels.len() {
            return;
        }
        self.dismiss(window, cx);
        if index != self.selected {
            cx.emit(Selected(index));
        }
    }

    fn key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = &event.keystroke;
        if stroke.key == "tab"
            && self.open
            && !stroke.modifiers.control
            && !stroke.modifiers.alt
            && !stroke.modifiers.platform
            && !stroke.modifiers.function
        {
            // Return to the trigger before the shell advances its normal tab order.
            self.dismiss(window, cx);
            return;
        }
        if stroke.modifiers.modified() || !self.enabled {
            return;
        }
        if !self.open {
            if matches!(stroke.key.as_str(), "up" | "down") {
                self.toggle(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let focused = self
            .options
            .iter()
            .position(|focus| focus.is_focused(window))
            .unwrap_or(self.selected);
        let next = match stroke.key.as_str() {
            "escape" => {
                self.dismiss(window, cx);
                cx.stop_propagation();
                return;
            }
            "up" => focused.saturating_sub(1),
            "down" => (focused + 1).min(self.options.len() - 1),
            "home" => 0,
            "end" => self.options.len() - 1,
            _ => return,
        };
        window.focus(&self.options[next], cx);
        cx.stop_propagation();
    }
}

impl Render for Dropdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let open = self.open;
        let mut trigger = Button::new(
            "dropdown-trigger",
            self.labels[self.selected],
            Tone::Standard,
        );
        trigger.alternate_labels = self.labels;
        if self.enabled {
            trigger.state = ActionState::Enabled(Box::new(
                cx.listener(|view, _, window, cx| view.toggle(window, cx)),
            ));
        }
        let trigger = components::icon_action(trigger, IconRole::Expand, palette, window)
            .role(Role::ComboBox)
            .aria_label(format!("{}: {}", self.name, self.labels[self.selected]))
            .aria_expanded(open)
            .when_some(self.option_hints[self.selected], |trigger, hint| {
                let trigger = trigger.aria_description(hint);
                if open {
                    trigger
                } else {
                    components::with_tooltip(trigger, hint, palette)
                }
            })
            .when(self.enabled, |trigger| trigger.track_focus(&self.focus));
        let selector = self
            .anchor
            .track(trigger, open)
            .id("dropdown-selector")
            .when(open, |element| {
                element.key_context(crate::text_input::LOCAL_INPUT_CONTEXT)
            })
            .on_key_down(cx.listener(Self::key_down));
        let Some(target) = self.anchor.bounds().filter(|_| open) else {
            return selector;
        };
        let text_offset = components::control_text_offset(window);
        let menu = menu_panel("dropdown-menu", palette)
            .role(Role::ListBox)
            .aria_label(self.name)
            // The trigger already reserves enough space for the widest label and chevron.
            .w(target.size.width)
            .on_mouse_down_out(
                cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                    // A trigger click toggles the menu instead of dismissing and reopening it.
                    if !view.anchor.contains(event.position) {
                        // Restore focus before the outside click is dispatched; a clicked
                        // control can then take focus normally.
                        view.dismiss(window, cx);
                    }
                }),
            )
            .children(self.labels.iter().zip(&self.options).enumerate().map(
                |(index, (&label, focus))| {
                    let option = menu_option(
                        ("dropdown-option", index),
                        label,
                        self.selected == index,
                        false,
                        palette,
                        text_offset,
                    )
                    .track_focus(focus)
                    .tab_stop(false);
                    let option = option.on_click(cx.listener(move |view, _, window, cx| {
                        view.choose(index, window, cx);
                    }));
                    option.when_some(self.option_hints[index], |option, hint| {
                        super::tooltip::positioned_tooltip(
                            option.aria_description(hint),
                            hint.into(),
                            palette,
                            true,
                        )
                    })
                },
            ));
        selector.child(
            deferred(popup_below(
                target,
                Anchor::BottomLeft,
                menu,
                "dropdown-entry",
            ))
            .priority(1),
        )
    }
}
