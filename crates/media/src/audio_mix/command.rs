use std::{ffi::OsString, fmt, path::Path};

use crate::media::{container::MediaContainer, model::MediaFile};

use super::model::{
    AudioMixRequest, LoudnessNormalization, LoudnessTargets, MixedAudioLayout,
    MixedAudioLayoutError, OutputContainer, SelectedAudioTrack, resolve_mixed_audio_layout,
};

const MIXED_AUDIO_LABEL: &str = "mixed";
const PRE_LIMIT_LABEL: &str = "pre_limit";
const PRE_NORMALIZATION_LABEL: &str = "pre_norm";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfmpegInvocation {
    pub args: Vec<OsString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioMixCommandError {
    MissingVideoStream,
    NoAudioStreamsSelected,
    MixedAudioLayout(MixedAudioLayoutError),
}

impl fmt::Display for AudioMixCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingVideoStream => write!(f, "audio mix command requires a video stream"),
            Self::NoAudioStreamsSelected => {
                write!(
                    f,
                    "audio mix command requires at least one selected audio stream"
                )
            }
            Self::MixedAudioLayout(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for AudioMixCommandError {}

/// Build the structured FFmpeg arguments for an already validated Audio Mix request.
///
/// Stream-existence and duplicate-selection rules remain owned by request validation. This
/// builder only guards the structural inputs required to create a valid filter graph and primary
/// video mapping.
pub fn build_audio_mix_invocation(
    request: &AudioMixRequest,
    media: &MediaFile,
) -> Result<FfmpegInvocation, AudioMixCommandError> {
    if media.video_streams.is_empty() {
        return Err(AudioMixCommandError::MissingVideoStream);
    }

    if request.selected_tracks.is_empty() {
        return Err(AudioMixCommandError::NoAudioStreamsSelected);
    }
    let mixed_layout = resolve_mixed_audio_layout(&request.selected_tracks, &media.audio_streams)
        .map_err(AudioMixCommandError::MixedAudioLayout)?;

    Ok(build_audio_mix_invocation_to(
        request,
        media,
        mixed_layout,
        &request.output,
    ))
}

pub(crate) fn build_audio_mix_invocation_to(
    request: &AudioMixRequest,
    media: &MediaFile,
    mixed_layout: MixedAudioLayout,
    output: &Path,
) -> FfmpegInvocation {
    let mut args = vec![
        OsString::from("-i"),
        request.input.as_os_str().to_os_string(),
        OsString::from("-filter_complex"),
        OsString::from(mix_filter(
            &request.selected_tracks,
            request.normalization,
            mixed_layout,
        )),
    ];

    match request.container {
        OutputContainer::Mp4 => {
            append_mp4_mapping(&mut args, media.video_streams[0].stream_index);
            media.append_subtitle_copy(&mut args, MediaContainer::Mp4);
        }
        OutputContainer::Mkv => {
            append_mkv_mapping(&mut args);
            media.append_subtitle_copy(&mut args, MediaContainer::Matroska);
        }
    }

    if request.keep_source_tracks {
        args.extend(["-disposition:a:0".into(), "default".into()]);
        if request.container == OutputContainer::Mp4 {
            args.extend(["-metadata:s:a:0".into(), "handler_name=Mixed Audio".into()]);
        }
        for (position, track) in media.audio_streams.iter().enumerate() {
            let index = position + 1;
            args.extend([
                "-map".into(),
                format!("0:{}", track.stream_index).into(),
                format!("-c:a:{index}").into(),
                "copy".into(),
                format!("-disposition:a:{index}").into(),
                "-default".into(),
            ]);
            // MP4 exposes track names through handler_name.
            if request.container == OutputContainer::Mp4
                && let Some(title) = &track.title
            {
                args.extend([
                    format!("-metadata:s:a:{index}").into(),
                    format!("handler_name={title}").into(),
                ]);
            }
        }
    }

    args.extend([
        OsString::from("-map_metadata"),
        OsString::from("0"),
        OsString::from("-map_chapters"),
        OsString::from("0"),
        OsString::from("-progress"),
        OsString::from("pipe:1"),
        OsString::from("-nostats"),
        OsString::from("-c:a:0"),
        OsString::from("aac"),
        OsString::from("-b:a:0"),
        format!("{}k", request.bitrate.kbps()).into(),
        OsString::from("-ar:a:0"),
        OsString::from("48000"),
        OsString::from("-metadata:s:a:0"),
        OsString::from("title=Mixed Audio"),
        output.as_os_str().to_os_string(),
    ]);

    FfmpegInvocation { args }
}

fn mix_filter(
    selected_tracks: &[SelectedAudioTrack],
    normalization: LoudnessNormalization,
    mixed_layout: MixedAudioLayout,
) -> String {
    let volume_stages = selected_tracks
        .iter()
        .enumerate()
        .map(|(position, track)| {
            format!(
                "[0:{}]volume={},aformat=channel_layouts={}[mix_{position}]",
                track.stream_index,
                track.gain,
                mixed_layout.ffmpeg_name(),
            )
        })
        .collect::<Vec<_>>()
        .join(";");
    let mix_inputs = selected_tracks
        .iter()
        .enumerate()
        .map(|(position, _)| format!("[mix_{position}]"))
        .collect::<String>();

    match normalization {
        LoudnessNormalization::Off => format!(
            "{volume_stages};{mix_inputs}amix=inputs={}:duration=longest:normalize=0[{PRE_LIMIT_LABEL}];[{PRE_LIMIT_LABEL}]alimiter=limit=0.95:level=0:latency=1[{MIXED_AUDIO_LABEL}]",
            selected_tracks.len(),
        ),
        LoudnessNormalization::Enabled(targets) => format!(
            "{volume_stages};{mix_inputs}amix=inputs={}:duration=longest:normalize=0[{PRE_NORMALIZATION_LABEL}]{}",
            selected_tracks.len(),
            loudness_normalization_stage(targets),
        ),
    }
}

fn loudness_normalization_stage(targets: LoudnessTargets) -> String {
    format!(
        ";[{PRE_NORMALIZATION_LABEL}]loudnorm=I={}:TP={}:LRA={}:linear=false[{MIXED_AUDIO_LABEL}]",
        decimal_tenths(targets.integrated_loudness_tenths()),
        decimal_tenths(targets.maximum_true_peak_tenths()),
        decimal_tenths(targets.loudness_range_tenths()),
    )
}

fn decimal_tenths(value: i16) -> String {
    let magnitude = i32::from(value).abs();
    let sign = if value < 0 { "-" } else { "" };
    format!("{sign}{}.{:01}", magnitude / 10, magnitude % 10)
}

fn append_mp4_mapping(args: &mut Vec<OsString>, primary_video_stream: u32) {
    args.extend([
        OsString::from("-map"),
        OsString::from(format!("0:{primary_video_stream}")),
        OsString::from("-map"),
        OsString::from(format!("[{MIXED_AUDIO_LABEL}]")),
        OsString::from("-c:v"),
        OsString::from("copy"),
    ]);
}

fn append_mkv_mapping(args: &mut Vec<OsString>) {
    args.extend([
        OsString::from("-map"),
        OsString::from("0"),
        OsString::from("-map"),
        OsString::from("-0:a"),
        OsString::from("-map"),
        OsString::from("-0:t?"),
        OsString::from("-map"),
        OsString::from(format!("[{MIXED_AUDIO_LABEL}]")),
        OsString::from("-map"),
        OsString::from("0:t?"),
        OsString::from("-c"),
        OsString::from("copy"),
        OsString::from("-c:v"),
        OsString::from("copy"),
    ]);
}
