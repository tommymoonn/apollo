//! Shared queue-backed operation form, output controls, and Start dispatch.

use super::ApolloRoot;
use ::ui::{
    components::{self, ActionState, Button, Tone},
    design::{METRICS as M, Palette, TextRole, ui_px},
};
use app_core::app::{Operation, QueueAction, queue::QueueEffect};
use app_core::settings::shortcuts::Command;
use gpui::{App, Context, FocusHandle, Window, div, prelude::*, rgba};

struct OutputControls {
    operation: Operation,
    session: u64,
    input: gpui::Entity<::ui::text_input::TextInput>,
    _subscription: gpui::Subscription,
    _observation: gpui::Subscription,
}

struct FormatControl {
    session: u64,
    operation: Operation,
    input: gpui::Entity<::ui::dropdown::Dropdown>,
    _subscription: gpui::Subscription,
}

struct QualityControl {
    session: u64,
    operation: Operation,
    labels: &'static [&'static str],
    input: gpui::Entity<::ui::dropdown::Dropdown>,
    _subscription: gpui::Subscription,
}

pub(super) struct OperationPresentation {
    output_controls: Option<OutputControls>,
    quality_control: Option<QualityControl>,
    format_control: Option<FormatControl>,
    browse_focus: FocusHandle,
}

impl OperationPresentation {
    pub(super) fn new(cx: &mut Context<ApolloRoot>) -> Self {
        Self {
            output_controls: None,
            quality_control: None,
            format_control: None,
            browse_focus: cx.focus_handle().tab_stop(true).tab_index(0),
        }
    }
}

impl ApolloRoot {
    fn operation_session(&self, operation: Operation) -> Option<u64> {
        match operation {
            Operation::Remux => self.core.remux_context().map(|context| context.0),
            Operation::AudioMix => self.core.audio_mix_context().map(|context| context.0),
            Operation::AudioExtract => self.core.audio_extract_context().map(|context| context.0),
            Operation::VideoUpscale => self.core.upscale_context().map(|context| context.0),
            Operation::FrameCapture => self.core.frame_draft_context().map(|context| context.0),
        }
    }

    pub(super) fn operation_format_control(
        &mut self,
        operation: Operation,
        session: u64,
        format_index: usize,
        enabled: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        use ::ui::dropdown::{Dropdown, Selected};
        let labels: &'static [&'static str] = match operation {
            Operation::AudioExtract => &crate::audio_extract::FORMAT_OPTIONS,
            Operation::FrameCapture => &crate::frame_capture::FORMAT_OPTIONS,
            Operation::Remux | Operation::VideoUpscale => &crate::remux::FORMAT_OPTIONS,
            Operation::AudioMix => &crate::audio_mix::FORMAT_OPTIONS,
        };
        if self
            .operation_ui
            .format_control
            .as_ref()
            .is_none_or(|control| control.session != session || control.operation != operation)
        {
            let format = cx.new(|cx| Dropdown::new("Output format", labels, format_index, cx));
            let format_subscription =
                cx.subscribe(&format, move |root, _, change: &Selected, cx| {
                    if !root.output_choice_editable(operation, session, cx) {
                        return;
                    }
                    let selected = match operation {
                        Operation::AudioExtract => {
                            crate::audio_extract::select_format(&mut root.core, session, change.0)
                        }
                        Operation::Remux => {
                            crate::remux::select_format(&mut root.core, session, change.0)
                        }
                        Operation::AudioMix => {
                            crate::audio_mix::select_format(&mut root.core, session, change.0)
                        }
                        Operation::FrameCapture => {
                            crate::frame_capture::select_format(&mut root.core, session, change.0)
                        }
                        Operation::VideoUpscale => {
                            let Some(&container) = crate::remux::FORMATS.get(change.0) else {
                                return;
                            };
                            let Some((_, draft)) = root.core.upscale_draft_mut(session) else {
                                return;
                            };
                            draft.set_container(container);
                            true
                        }
                    };
                    if selected {
                        cx.notify();
                    }
                });
            self.operation_ui.format_control = Some(FormatControl {
                session,
                operation,
                input: format,
                _subscription: format_subscription,
            });
        }
        let format = self.operation_ui.format_control.as_ref()?.input.clone();
        format.update(cx, |format, cx| {
            if operation == Operation::AudioMix {
                let source = self
                    .core
                    .audio_mix_context()
                    .and_then(|(_, media, _)| media);
                for (index, container) in crate::audio_mix::FORMATS.into_iter().enumerate() {
                    let hint = source
                        .filter(|media| !container.preserves_subtitles(media))
                        .map(|_| "Unsupported subtitles will be left out of the output.");
                    format.set_option_hint(index, hint, cx);
                }
            } else if operation == Operation::AudioExtract {
                let context = self.core.audio_extract_context();
                for (index, choice) in crate::audio_extract::FORMATS.into_iter().enumerate() {
                    let hint = context.and_then(|(_, media, draft)| {
                        crate::audio_extract::format_hint(
                            choice,
                            media?,
                            draft.selected_stream_index(),
                        )
                    });
                    format.set_option_hint(index, hint, cx);
                }
            } else if operation == Operation::VideoUpscale {
                let source = self.core.upscale_context().and_then(|(_, media, _)| media);
                for (index, container) in crate::remux::FORMATS.into_iter().enumerate() {
                    let hint =
                        source.and_then(|media| crate::upscale::format_hint(container, media));
                    format.set_option_hint(index, hint, cx);
                }
            }
            format.sync(format_index, enabled, palette, cx)
        });
        Some(div().flex_shrink_0().child(format))
    }

    fn output_choice_editable(&self, operation: Operation, session: u64, cx: &App) -> bool {
        self.can_navigate()
            && self.operation_editing_enabled()
            && self.operation_session(operation) == Some(session)
            && !self.output_composing(session, cx)
    }

    /// The bitrate or bit-depth row. Fixed-quality formats keep the row so Output never moves.
    fn operation_quality_row(
        &mut self,
        operation: Operation,
        session: u64,
        enabled: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        use crate::audio_extract::{QualityChoice, fixed_quality};
        use ::media::media::bitrate::AudioBitrate;
        use ::ui::dropdown::{Dropdown, Selected};
        let choice = match operation {
            Operation::AudioMix => self.core.audio_mix_context().map(|(_, _, draft)| {
                Ok(QualityChoice {
                    name: "Mix bitrate",
                    ..QualityChoice::bitrate(draft.bitrate())
                })
            }),
            Operation::AudioExtract => self.core.audio_extract_context().map(|(_, _, draft)| {
                QualityChoice::extract(draft.format(), draft.quality())
                    .ok_or(fixed_quality(draft.format()))
            }),
            _ => None,
        }?;
        let row = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(ui_px(M.compact))
                .min_h(ui_px(M.compact_height))
                .flex_wrap()
                .child(if operation == Operation::AudioMix {
                    // Match the option headings directly above it.
                    components::heading(label)
                } else {
                    TextRole::Control.apply(div()).child(label)
                })
        };
        let choice = match choice {
            Ok(choice) => choice,
            Err(fixed) => {
                return Some(
                    row("Bitrate").child(
                        TextRole::Secondary
                            .apply(div())
                            .text_color(rgba(palette.secondary()))
                            .child(fixed),
                    ),
                );
            }
        };
        if self
            .operation_ui
            .quality_control
            .as_ref()
            .is_none_or(|control| {
                control.session != session
                    || control.operation != operation
                    || control.labels != choice.labels
            })
        {
            let input = cx.new(|cx| Dropdown::new(choice.name, choice.labels, choice.selected, cx));
            let subscription = cx.subscribe(&input, move |root, _, change: &Selected, cx| {
                if !root.output_choice_editable(operation, session, cx) {
                    return;
                }
                if operation == Operation::AudioMix {
                    root.core.edit_audio_mix(
                        session,
                        app_core::app::audio_mix::MixerAction::Bitrate(AudioBitrate::ALL[change.0]),
                    );
                } else if let Some((_, draft)) = root.core.audio_extract_draft_mut(session) {
                    let mut quality = draft.quality();
                    crate::audio_extract::set_quality(&mut quality, draft.format(), change.0);
                    draft.set_quality(quality);
                }
                cx.notify();
            });
            self.operation_ui.quality_control = Some(QualityControl {
                session,
                operation,
                labels: choice.labels,
                input,
                _subscription: subscription,
            });
        }
        let input = self.operation_ui.quality_control.as_ref()?.input.clone();
        input.update(cx, |input, cx| {
            for (index, &hint) in choice.hints.iter().enumerate() {
                input.set_option_hint(index, Some(hint), cx);
            }
            input.sync(choice.selected, enabled, palette, cx);
        });
        Some(row(choice.name).child(input))
    }

    pub(super) fn operation_form(
        &mut self,
        operation: Operation,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (gpui::Div, Option<gpui::Div>) {
        use crate::output;
        use ::ui::text_input::{Changed, TextInput};
        use app_core::app::dialogs::OutputDraft;
        // No setting can make these work, so the form gives way to one plain state.
        if matches!(
            operation,
            Operation::AudioMix | Operation::VideoUpscale | Operation::FrameCapture
        ) && self
            .core
            .source_workspace_media()
            .is_some_and(|media| media.video_streams.is_empty())
        {
            // Fix first lands here with nothing to focus.
            self.queue_ui.focus_fix = None;
            return (
                components::centered_state(
                    components::StateIcon::Unavailable,
                    "No video track",
                    None,
                    None,
                    palette,
                ),
                None,
            );
        }
        let controls = crate::queue::Controls::for_app(&self.core);
        // The footer explanation already names this file's blocker when it is
        // the first fix; never repeat it beneath the output controls.
        let footer_owns_source = self.core.source_workspace_entry_id().is_some_and(|id| {
            controls
                .start_blocker
                .as_ref()
                .and_then(|status| status.first_fix)
                == Some(app_core::app::queue::WaitingTarget::Pending(id))
        });
        let mixer_sections =
            (operation == Operation::AudioMix).then(|| self.mixer_sections(palette, window, cx));
        let extract_sections =
            (operation == Operation::AudioExtract).then(|| self.extract_sections(palette, cx));
        let (upscale_sections, upscale_ready) = if operation == Operation::VideoUpscale {
            let (body, ready) = self.upscale_form(palette, window, cx, footer_owns_source);
            (Some(body), ready)
        } else {
            (None, true)
        };
        let frame_sections =
            (operation == Operation::FrameCapture).then(|| self.frame_form(palette, window, cx));
        let snapshot = match operation {
            Operation::Remux => crate::remux::output_snapshot(&self.core, footer_owns_source),
            Operation::AudioMix => crate::audio_mix::output_snapshot(&mut self.core),
            Operation::AudioExtract => crate::audio_extract::output_snapshot(&self.core),
            Operation::VideoUpscale => crate::upscale::output_snapshot(&self.core),
            Operation::FrameCapture => crate::frame_capture::output_snapshot(&self.core),
        };
        let Some((session, format_index, directory, stem, editable_name, feedback)) = snapshot
        else {
            return (
                components::centered_state(
                    components::StateIcon::Error,
                    "Source unavailable",
                    Some("Return to file selection or the queue and choose a source.".into()),
                    None,
                    palette,
                ),
                None,
            );
        };
        let valid =
            self.core.source_workspace_media().is_some() && feedback.is_none() && upscale_ready;
        let extract_extensions = crate::audio_extract::FORMATS
            .map(::media::audio_extract::model::AudioExtractFormat::extension);
        let remux_extensions =
            crate::remux::FORMATS.map(::media::media::container::MediaContainer::extension);
        let mix_extensions =
            crate::audio_mix::FORMATS.map(::media::audio_mix::model::OutputContainer::extension);
        let extensions: &[&str] = match operation {
            Operation::AudioExtract => &extract_extensions,
            Operation::AudioMix => &mix_extensions,
            Operation::Remux | Operation::VideoUpscale => &remux_extensions,
            Operation::FrameCapture => &["png", "jpg"],
        };
        let extension = extensions[format_index];
        let enabled = self.operation_editing_enabled();
        if self
            .operation_ui
            .output_controls
            .as_ref()
            .is_none_or(|field| field.session != session || field.operation != operation)
        {
            let input = cx.new(|cx| TextInput::new_labeled(stem.clone(), "Filename stem", cx));
            let subscription = cx.subscribe(&input, move |root, _, change: &Changed, cx| {
                if !root.operation_editing_enabled() {
                    return;
                }
                match operation {
                    Operation::Remux => {
                        if let Some(draft) = root.core.remux_draft_mut(session) {
                            draft.set_output_filename_stem(change.0.clone().into());
                        }
                    }
                    Operation::AudioMix => {
                        if let Some((_, draft)) = root.core.audio_mix_draft_mut(session) {
                            draft.set_output_filename_stem(change.0.clone().into());
                        }
                    }
                    Operation::AudioExtract => {
                        if let Some((_, draft)) = root.core.audio_extract_draft_mut(session) {
                            draft.set_output_filename_stem(change.0.clone().into());
                        }
                    }
                    Operation::VideoUpscale => {
                        if let Some((_, draft)) = root.core.upscale_draft_mut(session) {
                            draft.set_output_filename_stem(change.0.clone().into());
                        }
                    }
                    Operation::FrameCapture => {
                        if let Some(draft) = root.core.frame_draft_mut(session) {
                            draft.set_output_filename_stem(change.0.clone().into());
                        }
                    }
                }
                cx.notify();
            });
            // Composition can change action readiness even before the typed value changes.
            let observation = cx.observe(&input, |_, _, cx| cx.notify());
            self.operation_ui.output_controls = Some(OutputControls {
                operation,
                session,
                input,
                _subscription: subscription,
                _observation: observation,
            });
        }
        let input = self
            .operation_ui
            .output_controls
            .as_ref()
            .expect("filename for current session")
            .input
            .clone();
        input.update(cx, |input, _| {
            // Preserve an in-progress composition if metadata changes the generated name.
            if input.composing() && enabled && editable_name {
                input.sync_settled_text(&stem, true, palette, window);
            } else {
                input.sync(&stem, enabled && editable_name, palette);
            }
        });
        let composing = input.read(cx).composing();
        let actions_enabled = enabled && !composing;
        let format = self.operation_format_control(
            operation,
            session,
            format_index,
            actions_enabled,
            palette,
            cx,
        );
        let quality_row =
            self.operation_quality_row(operation, session, actions_enabled, palette, cx);
        let mut browse = Button::new("browse-output", "Browse", Tone::Standard);
        browse.alternate_labels = &["Browse"];
        if self.intake.is_pending() && self.intake.is_browsing_output() {
            browse.state = ActionState::Busy;
        } else if actions_enabled {
            browse.state =
                ActionState::Enabled(Box::new(cx.listener(move |root, event, window, cx| {
                    if !root.operation_editing_enabled() {
                        return;
                    }
                    if root.output_composing(session, cx) {
                        return;
                    }
                    let request = match operation {
                        Operation::Remux => root
                            .core
                            .remux_context()
                            .filter(|context| context.0 == session)
                            .map(|(id, _, draft)| OutputDraft::Remux(draft).request(id)),
                        Operation::AudioMix => root
                            .core
                            .audio_mix_context()
                            .filter(|context| context.0 == session)
                            .map(|(id, _, draft)| OutputDraft::AudioMix(draft).request(id)),
                        Operation::AudioExtract => root
                            .core
                            .audio_extract_context()
                            .filter(|context| context.0 == session)
                            .map(|(id, _, draft)| OutputDraft::AudioExtract(draft).request(id)),
                        Operation::VideoUpscale => root
                            .core
                            .upscale_context()
                            .filter(|context| context.0 == session)
                            .map(|(id, _, draft)| OutputDraft::Upscale(draft).request(id)),
                        Operation::FrameCapture => root
                            .core
                            .frame_draft_context()
                            .filter(|context| context.0 == session)
                            .map(|(id, _, draft)| OutputDraft::FrameCapture(draft).request(id)),
                    };
                    let Some(request) = request else {
                        return;
                    };
                    // Keep keyboard traversal intact, but do not restore a mouse
                    // activation to a focused Browse button after the native dialog.
                    let focus = if matches!(event, gpui::ClickEvent::Keyboard(_)) {
                        &root.operation_ui.browse_focus
                    } else {
                        &root.focus
                    };
                    window.focus(focus, cx);
                    root.start_file_dialog(request, window, cx);
                })));
        }
        let browse_enabled = matches!(&browse.state, ActionState::Enabled(_));
        let browse = browse
            .render(palette, window)
            .when(browse_enabled, |button| {
                button.track_focus(&self.operation_ui.browse_focus)
            });
        let error = self
            .core
            .operation_action_error()
            .filter(|(owner, _)| *owner == operation)
            .map(|(_, error)| error);
        let body = div()
            .flex()
            .flex_col()
            .gap(ui_px(M.related))
            .w_full()
            .min_w_0()
            .children(upscale_sections)
            .children(frame_sections)
            .children(mixer_sections.into_iter().flatten())
            .children(extract_sections.into_iter().flatten())
            .children(quality_row.map(|row| {
                div()
                    .flex()
                    .flex_col()
                    .gap(ui_px(M.related))
                    .child(row)
                    .child(components::separator(palette))
            }))
            .child(
                output::OutputRow {
                    format,
                    filename: input,
                    extension,
                    extensions,
                    directory: &directory,
                    browse,
                }
                .render(palette, window),
            )
            .children(
                self.core
                    .source_workspace_error()
                    .filter(|_| !footer_owns_source)
                    .map(|error| {
                        self.inspection_recovery(
                            format!("Could not inspect file: {error}"),
                            palette,
                            window,
                            cx,
                        )
                    }),
            )
            .children((!editable_name).then(|| {
                components::inline_message(
                    "This filename cannot be represented as text. Use Browse to choose a new name.",
                    palette,
                )
            }))
            .children(
                feedback
                    .filter(|text| {
                        !(footer_owns_source
                            && controls
                                .start_blocker
                                .as_ref()
                                .is_some_and(|blocker| blocker.reason.ends_with(text)))
                    })
                    .filter(|_| {
                        operation != Operation::FrameCapture
                            || self.core.frame_context().is_some_and(|(media, editor)| {
                                editor.selection.valid_position(media).is_some()
                            })
                    })
                    .map(|text| components::inline_message(text, palette)),
            )
            .children(
                self.core
                    .source_readiness_error()
                    .filter(|_| !footer_owns_source)
                    .map(|error| self.inspection_recovery(error.to_owned(), palette, window, cx)),
            )
            .children(error.map(|error| {
                components::inline_message(
                    match error.guidance() {
                        Some(guidance) => format!("{} {guidance}", error.message()),
                        None => error.message().to_owned(),
                    },
                    palette,
                )
            }))
            .children(
                self.core
                    .queue_action_error()
                    .map(|error| components::inline_message(error.clone(), palette)),
            );
        let ready = actions_enabled
            && valid
            && (operation != Operation::VideoUpscale || self.upscale_fields_valid(session, cx))
            && (operation != Operation::FrameCapture || self.frame_fields_ready(session, cx));
        let mut actions = Vec::new();
        if operation == Operation::FrameCapture {
            actions.push(self.frame_copy_button(session, palette, window, cx));
        }
        if self.core.source_workspace_entry_id().is_none()
            || !self.core.source_workspace_is_editable()
        {
            return (body, Some(components::action_bar(None, actions)));
        }
        if self.queue_ui.focus_fix.is_some()
            && self.queue_ui.focus_fix.take() == self.core.source_workspace_entry_id()
        {
            cx.on_next_frame(window, move |root, window, cx| {
                if root.operation_session(operation) == Some(session)
                    && root.focus.is_focused(window)
                {
                    // A changed or missing source is fixed by Retry, not by an edit.
                    if root.core.source_workspace_can_retry_inspection() {
                        window.focus(&root.queue_ui.fix_focus, cx);
                    } else {
                        root.focus_output(window, cx);
                    }
                }
            });
        }
        let next_run = !self.core.queue().scheduler().can_edit();
        let label = if next_run {
            "View queue"
        } else {
            controls.primary_label
        };
        let mut start = Button::new("start-processing", label, Tone::Primary);
        start.alternate_labels = &[
            "Start processing",
            "Start queue",
            "Cancel start",
            "Cancelling",
            "View queue",
        ];
        let mut message = controls.explanation();
        if next_run {
            message = "This file is for the next run.".into();
            if self.can_navigate() {
                start.state = ActionState::Enabled(Box::new(cx.listener(|root, _, window, cx| {
                    root.navigate(app_core::app::Application::enter_queue, window, cx);
                })));
            }
        } else if controls.primary == Some(QueueAction::CancelAdmission) && self.can_navigate() {
            start.state = ActionState::Enabled(self.shortcut_click(
                Command::StopAfterCurrent,
                cx,
                |root, _, cx| {
                    if root.can_navigate() && root.core.admission_active() {
                        root.core.queue_action(QueueAction::CancelAdmission, || {
                            root.lifecycle.progress_wake.begin()
                        });
                        cx.notify();
                    }
                },
            ));
        } else if controls.primary == Some(QueueAction::Start) {
            if ready {
                start.state = ActionState::Enabled(self.shortcut_click(
                    Command::Start,
                    cx,
                    move |root, window, cx| {
                        root.start_source_workspace(operation, session, window, cx)
                    },
                ));
            } else {
                message = "Complete the operation settings before processing.".into();
            }
        }
        let enabled = matches!(start.state, ActionState::Enabled(_));
        actions.push(
            start
                .render(palette, window)
                .track_focus(&self.queue_ui.primary_focus)
                .tab_stop(enabled)
                .when(!message.is_empty(), |button| {
                    button.aria_description(message.clone())
                }),
        );
        // A message moves above the actions when both no longer fit on one row.
        let min_width = if message.is_empty() { 0. } else { 240. };
        let explanation = self
            .start_explanation(
                message,
                controls.start_blocker.and_then(|blocker| blocker.first_fix),
                palette,
                window,
                cx,
            )
            .flex_1()
            .min_w(ui_px(min_width));
        (
            body,
            Some(components::action_bar(Some(explanation), actions)),
        )
    }

    pub(super) fn focus_output(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = &self.operation_ui.output_controls {
            window.focus(&field.input.read(cx).focus_handle(), cx);
        }
    }

    pub(super) fn output_composing(&self, session: u64, cx: &App) -> bool {
        self.operation_ui
            .output_controls
            .as_ref()
            .is_some_and(|field| field.session == session && field.input.read(cx).composing())
    }

    fn start_source_workspace(
        &mut self,
        operation: Operation,
        session: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_navigate()
            || self.core.source_workspace_entry_id().is_none()
            || !self.core.source_workspace_is_editable()
            || self.operation_session(operation) != Some(session)
            || self.output_composing(session, cx)
            || (operation == Operation::VideoUpscale && !self.upscale_fields_valid(session, cx))
            || (operation == Operation::FrameCapture && !self.frame_fields_ready(session, cx))
        {
            return;
        }
        let progress = &mut self.lifecycle.progress_wake;
        if matches!(
            self.core
                .queue_action(QueueAction::Start, || progress.begin()),
            QueueEffect::Handled(true)
        ) {
            let queue_action_error = self.core.queue_action_error_mut().take();
            if self.core.enter_queue() {
                *self.core.queue_action_error_mut() = queue_action_error;
                self.invalidate_drag();
                self.resume_frame_position(cx);
                window.focus(&self.queue_ui.primary_focus, cx);
            } else {
                *self.core.queue_action_error_mut() = queue_action_error;
            }
        }
        cx.notify();
    }

    pub(super) fn retire_operation_controls(&mut self) {
        if self
            .operation_ui
            .output_controls
            .as_ref()
            .is_some_and(|field| self.operation_session(field.operation) != Some(field.session))
        {
            self.operation_ui.output_controls = None;
        }
        if self
            .operation_ui
            .format_control
            .as_ref()
            .is_some_and(|field| self.operation_session(field.operation) != Some(field.session))
        {
            self.operation_ui.format_control = None;
        }
        if self
            .operation_ui
            .quality_control
            .as_ref()
            .is_some_and(|field| self.operation_session(field.operation) != Some(field.session))
        {
            self.operation_ui.quality_control = None;
        }
    }
}
