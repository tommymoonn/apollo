#[cfg(test)]
use ::media::audio_extract::draft::AudioExtractDraft;
use ::media::audio_extract::draft::AudioExtractReadyError;
#[cfg(windows)]
use ::media::audio_extract::model::{
    AudioExtractFormat, AudioExtractQuality, OpusBitrate, WavBitDepth,
};
#[cfg(windows)]
use ::media::media::bitrate::AudioBitrate;
use ::media::{
    audio_extract::validation::AudioExtractValidationError,
    media::{model::MediaFile, output::MediaOutputError},
};
#[cfg(windows)]
pub(super) const FORMATS: [AudioExtractFormat; 6] = [
    AudioExtractFormat::Original,
    AudioExtractFormat::Aac,
    AudioExtractFormat::Mp3,
    AudioExtractFormat::Opus,
    AudioExtractFormat::Flac,
    AudioExtractFormat::Wav,
];
#[cfg(windows)]
pub(super) const FORMAT_OPTIONS: [&str; 6] = ["Original", "AAC", "MP3", "Opus", "FLAC", "WAV"];
#[cfg(windows)]
pub(super) const BITRATE_OPTIONS: [&str; AudioBitrate::ALL.len()] =
    ["128 kbps", "192 kbps", "256 kbps", "320 kbps"];
#[cfg(windows)]
pub(super) const BITRATE_HINT: &str = "Higher bitrates keep more detail and make larger files. Mono or low sample rate audio may use less.";

/// The contextual choice beside the format: bitrate for lossy formats, bit depth for WAV.
#[cfg(windows)]
pub(super) struct QualityChoice {
    pub(super) name: &'static str,
    pub(super) labels: &'static [&'static str],
    pub(super) hints: &'static [&'static str],
    pub(super) selected: usize,
}

#[cfg(windows)]
impl QualityChoice {
    pub(super) fn bitrate(selected: AudioBitrate) -> Self {
        Self {
            name: "Bitrate",
            labels: &BITRATE_OPTIONS,
            hints: &[BITRATE_HINT; BITRATE_OPTIONS.len()],
            selected: position(&AudioBitrate::ALL, selected),
        }
    }

    pub(super) fn extract(
        format: AudioExtractFormat,
        quality: AudioExtractQuality,
    ) -> Option<Self> {
        match format {
            AudioExtractFormat::Original | AudioExtractFormat::Flac => None,
            AudioExtractFormat::Aac => Some(Self::bitrate(quality.aac)),
            AudioExtractFormat::Mp3 => Some(Self::bitrate(quality.mp3)),
            AudioExtractFormat::Opus => Some(Self {
                name: "Bitrate",
                labels: &["96 kbps", "128 kbps", "160 kbps", "192 kbps", "256 kbps"],
                hints: &[BITRATE_HINT; OpusBitrate::ALL.len()],
                selected: position(&OpusBitrate::ALL, quality.opus),
            }),
            AudioExtractFormat::Wav => Some(Self {
                name: "Bit depth",
                labels: &["16-bit", "24-bit"],
                hints: &[
                    "Smaller files, but reduces detail in sources above 16-bit.",
                    "Keeps full detail in sources up to 24-bit.",
                ],
                selected: position(&WavBitDepth::ALL, quality.wav),
            }),
        }
    }
}

/// Shown in place of the choice for formats whose quality is fixed.
#[cfg(windows)]
pub(super) fn fixed_quality(format: AudioExtractFormat) -> &'static str {
    match format {
        AudioExtractFormat::Original => "Same as source",
        _ => "Lossless",
    }
}

#[cfg(windows)]
fn position<T: PartialEq>(choices: &[T], selected: T) -> usize {
    choices
        .iter()
        .position(|choice| *choice == selected)
        .expect("offered choice")
}

/// Apply a `QualityChoice` index to the value remembered for `format`.
#[cfg(windows)]
pub(super) fn set_quality(
    quality: &mut AudioExtractQuality,
    format: AudioExtractFormat,
    index: usize,
) {
    match format {
        AudioExtractFormat::Original | AudioExtractFormat::Flac => {}
        AudioExtractFormat::Aac => quality.aac = AudioBitrate::ALL[index],
        AudioExtractFormat::Mp3 => quality.mp3 = AudioBitrate::ALL[index],
        AudioExtractFormat::Opus => quality.opus = OpusBitrate::ALL[index],
        AudioExtractFormat::Wav => quality.wav = WavBitDepth::ALL[index],
    }
}

/// Why the selected track cannot use `format`, shown before the format is chosen.
#[cfg(windows)]
pub(super) fn format_hint(
    format: AudioExtractFormat,
    media: &MediaFile,
    stream_index: Option<u32>,
) -> Option<&'static str> {
    let stream = media
        .audio_streams
        .iter()
        .find(|stream| Some(stream.stream_index) == stream_index)?;
    (!format.supports_channels(stream)).then_some(match format {
        AudioExtractFormat::Mp3 => "MP3 supports only mono and stereo tracks.",
        _ => "This track's channel layout is not supported.",
    })
}
pub(super) const NO_AUDIO_FEEDBACK: &str = "This source has no audio tracks to extract.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioExtractPresentation {
    pub(super) tracks: Vec<AudioTrackPresentation>,
}

impl AudioExtractPresentation {
    pub fn new(media: &MediaFile) -> Self {
        Self {
            tracks: media
                .audio_streams
                .iter()
                .map(|stream| AudioTrackPresentation {
                    stream_index: stream.stream_index,
                    title: stream
                        .title
                        .as_deref()
                        .map(str::trim)
                        .filter(|title| !title.is_empty())
                        .unwrap_or("Untitled audio")
                        .to_owned(),
                    metadata: track_metadata(stream),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AudioTrackPresentation {
    pub(super) stream_index: u32,
    pub(super) title: String,
    pub(super) metadata: String,
}
fn track_metadata(stream: &::media::media::model::AudioStream) -> String {
    let mut parts = vec![format!("stream {}", stream.stream_index)];
    if let Some(channel) = stream
        .channel_layout
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(channel.to_owned());
    } else if let Some(channels) = stream.channels {
        parts.push(format!("{channels} ch"));
    }
    if let Some(language) = stream
        .language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(language.to_owned());
    }
    if let Some(codec) = stream
        .codec
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        parts.push(codec.to_ascii_uppercase());
    }
    parts.join(" · ")
}

pub(super) fn ready_feedback(error: &AudioExtractReadyError) -> Option<&'static str> {
    match error {
        AudioExtractReadyError::NoAudioStreams => Some(NO_AUDIO_FEEDBACK),
        AudioExtractReadyError::TrackRequired => Some("Select one audio track."),
        AudioExtractReadyError::Request(AudioExtractValidationError::OutputExtensionMismatch {
            actual: None,
            ..
        })
        | AudioExtractReadyError::Request(AudioExtractValidationError::Output(
            MediaOutputError::InvalidOutputPath(_),
        )) => Some("Enter a usable output filename."),
        AudioExtractReadyError::Request(AudioExtractValidationError::OutputExtensionMismatch {
            ..
        }) => Some("Output filename must match the selected format."),
        AudioExtractReadyError::Request(
            AudioExtractValidationError::UnknownStreamIndex { .. }
            | AudioExtractValidationError::StreamIsNotAudio { .. },
        ) => Some("Choose an available audio track."),
        AudioExtractReadyError::Request(
            AudioExtractValidationError::Mp3ChannelLayout { .. }
            | AudioExtractValidationError::OpusChannelLayout { .. }
            | AudioExtractValidationError::Output(_),
        ) => None,
    }
}

#[cfg(windows)]
pub(super) fn format_index(format: AudioExtractFormat) -> usize {
    position(&FORMATS, format)
}

#[cfg(windows)]
pub(super) fn select_format(
    core: &mut app_core::app::Application,
    session: u64,
    index: usize,
) -> bool {
    if let Some(&format) = FORMATS.get(index)
        && let Some((_, draft)) = core.audio_extract_draft_mut(session)
    {
        draft.set_format(format);
        true
    } else {
        false
    }
}

#[cfg(windows)]
pub(super) fn output_snapshot(
    core: &app_core::app::Application,
) -> Option<crate::output::OutputSnapshot> {
    core.audio_extract_context().map(|(session, media, draft)| {
        let feedback = media.and_then(|media| {
            draft.validation(media).err().map(|error| {
                ready_feedback(&error)
                    .map(str::to_owned)
                    .unwrap_or_else(|| match error {
                        ::media::audio_extract::draft::AudioExtractReadyError::Request(error) => {
                            error.to_string()
                        }
                        ::media::audio_extract::draft::AudioExtractReadyError::NoAudioStreams => {
                            NO_AUDIO_FEEDBACK.to_owned()
                        }
                        ::media::audio_extract::draft::AudioExtractReadyError::TrackRequired => {
                            "Select one audio track.".to_owned()
                        }
                    })
            })
        });
        let format = format_index(draft.format());
        (
            session,
            format,
            draft.output_directory().to_path_buf(),
            draft.output_filename_stem().to_string_lossy().into_owned(),
            draft.output_filename_stem().to_str().is_some(),
            feedback,
        )
    })
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn quality_labels_name_the_value_each_choice_applies() {
        use super::{QualityChoice, set_quality};
        use ::media::audio_extract::model::AudioExtractFormat::{
            Aac, Flac, Mp3, Opus, Original, Wav,
        };
        assert!(QualityChoice::extract(Original, Default::default()).is_none());
        assert!(QualityChoice::extract(Flac, Default::default()).is_none());
        for format in [Aac, Mp3, Opus, Wav] {
            let labels = QualityChoice::extract(format, Default::default())
                .unwrap()
                .labels;
            for (index, label) in labels.iter().enumerate() {
                let mut quality = Default::default();
                set_quality(&mut quality, format, index);
                assert_eq!(
                    QualityChoice::extract(format, quality).unwrap().selected,
                    index
                );
                let value = match format {
                    Opus => format!("{} kbps", quality.opus.kbps()),
                    Aac => format!("{} kbps", quality.aac.kbps()),
                    Mp3 => format!("{} kbps", quality.mp3.kbps()),
                    _ => format!("{}-bit", quality.wav.bits()),
                };
                assert_eq!(value, *label);
            }
        }
    }

    use ::media::media::model::StreamKind;

    use super::{AudioExtractDraft, NO_AUDIO_FEEDBACK, ready_feedback};

    use crate::test_fixtures::audio_extract::media;

    #[test]
    fn duplicate_titles_keep_distinct_absolute_stream_metadata() {
        let mut media = media();
        media.audio_streams[1].title = media.audio_streams[0].title.clone();
        let presentation = super::AudioExtractPresentation::new(&media);
        assert_eq!(
            presentation
                .tracks
                .iter()
                .map(|track| track.stream_index)
                .collect::<Vec<_>>(),
            [3, 7]
        );
        assert_eq!(presentation.tracks[0].title, presentation.tracks[1].title);
        assert_ne!(
            presentation.tracks[0].metadata,
            presentation.tracks[1].metadata
        );
        assert!(presentation.tracks[1].metadata.contains("eng"));
        assert!(presentation.tracks[1].metadata.contains("OPUS"));
    }

    #[test]
    fn no_audio_source_is_non_runnable_with_clear_feedback() {
        let mut media = media();
        media.audio_streams.clear();
        media
            .streams
            .retain(|stream| stream.kind != StreamKind::Audio);
        let state = AudioExtractDraft::new(&media);
        assert_eq!(state.selected_stream_index(), None);
        assert!(!state.can_extract(&media));
        assert_eq!(
            ready_feedback(&state.validation(&media).unwrap_err()),
            Some(NO_AUDIO_FEEDBACK)
        );
    }
}
