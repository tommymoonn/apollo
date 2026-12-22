//! Media info header button and its non-modal details popover.
use super::ApolloRoot;
use crate::{
    media_info::{MediaInfo, StreamInfo},
    workspace::source_file_name,
};
use ::ui::{
    components::{self, ActionState, Button, IconRole, Tone},
    design::{METRICS as M, Palette, TextRole, ui_px},
    dropdown::{PopupAnchor, menu_panel, popup_below},
    motion::SmoothScroll,
    text_input::LOCAL_INPUT_CONTEXT,
};
use app_core::app::NavigationState;
use gpui::{
    Anchor, Context, Div, FocusHandle, KeyDownEvent, MouseDownEvent, Role, Stateful, Task, Window,
    deferred, div, prelude::*, px, rgba,
};
use std::time::Duration;

const LABEL: &str = "Media info";
const COPIED_FEEDBACK: Duration = Duration::from_millis(1_500);

pub(super) struct MediaInfoPresentation {
    /// Editor session whose details are shown.
    open: Option<u64>,
    trigger_focus: FocusHandle,
    copy_focus: FocusHandle,
    /// Present while the copy button confirms the last copy; dropping it cancels the reset.
    copied: Option<Task<()>>,
    anchor: PopupAnchor,
    scroll: SmoothScroll,
}

impl MediaInfoPresentation {
    pub(super) fn new(cx: &mut Context<ApolloRoot>) -> Self {
        Self {
            open: None,
            trigger_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            copy_focus: cx.focus_handle(),
            copied: None,
            anchor: PopupAnchor::default(),
            scroll: SmoothScroll::vertical(cx.entity_id()),
        }
    }
}

impl ApolloRoot {
    /// The session whose inspected metadata can be shown now.
    fn media_info_session(&self) -> Option<u64> {
        if !self.can_navigate()
            || !matches!(
                self.core.navigation(),
                NavigationState::SourceWorkspace { .. }
            )
        {
            return None;
        }
        self.core.source_workspace_media()?;
        self.core.source_workspace_session_id()
    }

    /// Close the popover when its source or route goes away without user dismissal.
    pub(super) fn retire_media_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.media_info.open.is_some() && self.media_info.open != self.media_info_session() {
            self.media_info.open = None;
            if self.media_info.copy_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
        }
    }

    pub(super) fn dismiss_media_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.media_info.open.take().is_some() {
            window.focus(&self.media_info.trigger_focus, cx);
            cx.notify();
        }
    }

    fn toggle_media_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.media_info.open.is_some() {
            self.dismiss_media_info(window, cx);
        } else if let Some(session) = self.media_info_session() {
            self.media_info.open = Some(session);
            self.media_info.copied = None;
            self.media_info.scroll.jump(0.);
            window.focus(&self.media_info.copy_focus, cx);
            cx.notify();
        }
    }

    fn copy_media_info(&mut self, cx: &mut Context<Self>) {
        let Some(media) = self.core.source_workspace_media() else {
            return;
        };
        let text = MediaInfo::new(media).copy_text(&source_file_name(&media.path));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        let timer = cx.background_executor().timer(COPIED_FEEDBACK);
        self.media_info.copied = Some(cx.spawn(async move |root, cx| {
            timer.await;
            let _ = root.update(cx, |root, cx| {
                root.media_info.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn media_info_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.media_info.open.is_none() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if key == "tab"
            && !(modifiers.control || modifiers.alt || modifiers.platform || modifiers.function)
        {
            // Return to the trigger before the shell advances its normal tab order.
            self.dismiss_media_info(window, cx);
            return;
        }
        if modifiers.modified() {
            return;
        }
        let scroll = &self.media_info.scroll;
        let line = ui_px(M.row_height);
        let page = (scroll.handle().bounds().size.height - line).max(line);
        match key {
            "escape" => self.dismiss_media_info(window, cx),
            "up" => scroll.slide(line, window, cx),
            "down" => scroll.slide(-line, window, cx),
            "pageup" => scroll.slide(page, window, cx),
            "pagedown" => scroll.slide(-page, window, cx),
            // The scroll owner clamps to its extent.
            "home" => scroll.slide(px(f32::MAX), window, cx),
            "end" => scroll.slide(px(f32::MIN), window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn media_info_button(
        &self,
        palette: Palette,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let enabled = self.media_info_session().is_some();
        let open = self.media_info.open.is_some();
        let mut trigger = Button::new("media-info", LABEL, Tone::Standard);
        if enabled {
            trigger.state = ActionState::Enabled(Box::new(
                cx.listener(|root, _, window, cx| root.toggle_media_info(window, cx)),
            ));
        }
        let trigger = trigger
            .render_icon_without_tooltip(IconRole::Info, palette, window)
            .aria_expanded(open);
        let trigger = if enabled {
            trigger
                .track_focus(&self.media_info.trigger_focus)
                .when(!open, |trigger| {
                    components::with_tooltip(trigger, LABEL, palette)
                })
        } else {
            let reason = if self.core.source_workspace_media().is_some() {
                "Unavailable while another action is open."
            } else {
                "Available after the file is checked."
            };
            components::with_tooltip(
                trigger.aria_description(reason),
                format!("{LABEL}: {reason}"),
                palette,
            )
        };
        let selector = self
            .media_info
            .anchor
            .track(trigger, open)
            .id("media-info-selector")
            .when(open, |element| element.key_context(LOCAL_INPUT_CONTEXT))
            .on_key_down(cx.listener(Self::media_info_key_down));
        let (true, Some(target), Some(media)) = (
            open,
            self.media_info.anchor.bounds(),
            self.core.source_workspace_media(),
        ) else {
            return selector;
        };
        let info = MediaInfo::new(media);
        let copied = self.media_info.copied.is_some();
        let label = if copied { "Copied" } else { "Copy details" };
        let mut copy = Button::new("copy-media-info", label, Tone::Quiet)
            .confirm_with(IconRole::Completed, copied);
        copy.state = ActionState::Enabled(Box::new(
            cx.listener(|root, _, _, cx| root.copy_media_info(cx)),
        ));
        let margin = ui_px(M.compact);
        let viewport = window.viewport_size();
        // Use the room beneath the button. In a short window the popover may cover
        // the header instead of shrinking to an unusable height.
        let height = (viewport.height - target.bottom() - ui_px(M.tight) - margin)
            .max(ui_px(220.))
            .min(ui_px(480.))
            .min(viewport.height - 2. * margin);
        let details = self
            .media_info
            .scroll
            .track(div().id("media-info-details").min_h_0().overflow_y_scroll())
            .flex()
            .flex_col()
            .gap(ui_px(M.related))
            .px(ui_px(M.compact))
            .pb(ui_px(M.compact))
            .child(file_details(&info, palette))
            .children(
                (!info.streams.is_empty()).then(|| components::separator(palette).flex_shrink_0()),
            )
            .children(
                info.streams
                    .iter()
                    .map(|stream| stream_details(stream, palette)),
            );
        let panel = menu_panel("media-info-popover", palette)
            .role(Role::Group)
            .aria_label(LABEL)
            .w(ui_px(360.).min(viewport.width - 2. * margin))
            .max_h(height)
            .gap(ui_px(M.compact))
            .on_mouse_down_out(cx.listener(|root, event: &MouseDownEvent, window, cx| {
                // A trigger click toggles the popover itself.
                if !root.media_info.anchor.contains(event.position) {
                    root.dismiss_media_info(window, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .pl(ui_px(M.compact))
                    .child(components::heading(LABEL))
                    .child(
                        copy.render_icon(IconRole::Copy, palette, window)
                            .track_focus(&self.media_info.copy_focus)
                            .tab_stop(false),
                    ),
            )
            .child(details);
        selector.child(
            deferred(
                popup_below(target, Anchor::BottomRight, panel, "media-info-entry")
                    .snap_to_window_with_margin(margin),
            )
            .priority(1),
        )
    }
}

fn file_details(info: &MediaInfo, palette: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(ui_px(M.tight))
        .children(info.file.iter().map(|(label, value)| {
            TextRole::Secondary
                .apply(div())
                .id(*label)
                .role(Role::Group)
                .aria_label(format!("{label}: {value}"))
                .flex()
                .justify_between()
                .gap(ui_px(M.related))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(rgba(palette.secondary()))
                        .child(*label),
                )
                .child(div().min_w_0().child(value.clone()))
        }))
}

fn stream_details(stream: &StreamInfo, palette: Palette) -> Stateful<Div> {
    TextRole::Secondary
        .apply(div())
        .id(("media-info-stream", stream.index as usize))
        .role(Role::Group)
        .aria_label(stream.description())
        .flex()
        .flex_col()
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .gap(ui_px(M.related))
                .child(
                    div()
                        .flex_shrink_0()
                        .child(format!("Stream {} · {}", stream.index, stream.kind)),
                )
                .children(stream.title.as_ref().map(|title| {
                    components::with_tooltip(
                        div()
                            .id("media-info-title")
                            .flex_1()
                            .min_w_0()
                            .text_right()
                            .truncate()
                            .child(title.clone()),
                        title.clone(),
                        palette,
                    )
                })),
        )
        .child(
            div()
                .text_color(rgba(palette.secondary()))
                .child(stream.summary.clone()),
        )
}
