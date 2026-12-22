use std::fmt;

use crate::media::{
    model::{AudioStream, MediaFile, StreamKind},
    output::{MediaOutputError, check_output_extension, validate_output_path},
};

use super::model::{AudioExtractFormat, AudioExtractRequest};

/// Surround layouts libopus encodes in FFmpeg's default channel mapping.
const OPUS_SURROUND_LAYOUTS: [&str; 6] = ["3.0", "quad", "5.0", "5.1", "6.1", "7.1"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioExtractValidationError {
    UnknownStreamIndex {
        stream_index: u32,
    },
    StreamIsNotAudio {
        stream_index: u32,
        kind: StreamKind,
    },
    Mp3ChannelLayout {
        layout: String,
    },
    OpusChannelLayout {
        layout: String,
    },
    OutputExtensionMismatch {
        expected: &'static str,
        actual: Option<String>,
    },
    Output(MediaOutputError),
}

impl fmt::Display for AudioExtractValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownStreamIndex { stream_index } => {
                write!(f, "source stream {stream_index} does not exist")
            }
            Self::StreamIsNotAudio { stream_index, kind } => {
                write!(f, "source stream {stream_index} is {kind:?}, not audio")
            }
            Self::Mp3ChannelLayout { layout } => write!(
                f,
                "MP3 supports only mono and stereo, and this track is {layout}. Choose Original or WAV to keep every channel."
            ),
            Self::OpusChannelLayout { layout } => write!(
                f,
                "Opus does not support this track's channel layout ({layout}). Choose Original or WAV to keep every channel."
            ),
            Self::OutputExtensionMismatch { expected, actual } => match actual {
                Some(actual) => write!(
                    f,
                    "output extension '.{actual}' does not match the selected '.{expected}' format"
                ),
                None => write!(
                    f,
                    "output path must use the '.{expected}' extension for the selected format"
                ),
            },
            Self::Output(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for AudioExtractValidationError {}

/// Validate an Audio Extract request without accessing the destination filesystem.
///
/// Destination preflight, numbered-name selection and staging remain owned by `MediaOutput`.
pub fn validate_audio_extract_request(
    request: &AudioExtractRequest,
    media: &MediaFile,
) -> Result<(), AudioExtractValidationError> {
    let stream = media
        .streams
        .iter()
        .find(|stream| stream.stream_index == request.audio_stream_index)
        .ok_or(AudioExtractValidationError::UnknownStreamIndex {
            stream_index: request.audio_stream_index,
        })?;

    if stream.kind != StreamKind::Audio {
        return Err(AudioExtractValidationError::StreamIsNotAudio {
            stream_index: stream.stream_index,
            kind: stream.kind,
        });
    }

    if let Some(stream) = media
        .audio_streams
        .iter()
        .find(|stream| stream.stream_index == request.audio_stream_index)
        && !request.format.supports_channels(stream)
    {
        let layout = channel_description(stream);
        return Err(match request.format {
            AudioExtractFormat::Opus => AudioExtractValidationError::OpusChannelLayout { layout },
            _ => AudioExtractValidationError::Mp3ChannelLayout { layout },
        });
    }

    validate_output_extension(request)?;
    validate_output_path(&request.output).map_err(AudioExtractValidationError::Output)
}

impl AudioExtractFormat {
    /// Whether the encoder keeps this stream's channels. Apollo never downmixes to fit.
    pub fn supports_channels(self, stream: &AudioStream) -> bool {
        let layout = stream.channel_layout.as_deref().unwrap_or_default().trim();
        let narrow = match stream.channels {
            Some(channels) => matches!(channels, 1 | 2),
            None => matches!(layout, "mono" | "stereo"),
        };
        match self {
            Self::Mp3 => narrow,
            Self::Opus => narrow || OPUS_SURROUND_LAYOUTS.contains(&layout),
            Self::Original | Self::Aac | Self::Flac | Self::Wav => true,
        }
    }
}

fn channel_description(stream: &AudioStream) -> String {
    stream
        .channel_layout
        .as_deref()
        .map(str::trim)
        .filter(|layout| !layout.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            stream
                .channels
                .map(|channels| format!("{channels} channels"))
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn validate_output_extension(
    request: &AudioExtractRequest,
) -> Result<(), AudioExtractValidationError> {
    let expected = request.format.extension();
    check_output_extension(&request.output, expected)
        .map_err(|actual| AudioExtractValidationError::OutputExtensionMismatch { expected, actual })
}
