use std::path::PathBuf;

use ::media::{
    audio_extract::{
        command::build_audio_extract_invocation,
        model::{
            AudioExtractFormat, AudioExtractMetadata, AudioExtractQuality, AudioExtractRequest,
            OpusBitrate, WavBitDepth,
        },
        validation::{AudioExtractValidationError, validate_audio_extract_request},
    },
    media::{
        bitrate::AudioBitrate,
        model::{AudioStream, MediaFile, MediaStream, StreamKind},
    },
};

fn request(format: AudioExtractFormat, stream_index: u32) -> AudioExtractRequest {
    AudioExtractRequest {
        input: PathBuf::from("C:/media/source recording.mkv"),
        output: PathBuf::from(format!(
            "C:/media/source recording-audio.{}",
            format.extension()
        )),
        audio_stream_index: stream_index,
        format,
        quality: Default::default(),
    }
}

fn media() -> MediaFile {
    MediaFile {
        path: PathBuf::from("C:/media/source recording.mkv"),
        format: Default::default(),
        duration: None,
        streams: vec![
            MediaStream {
                stream_index: 0,
                kind: StreamKind::Video,
                codec: Some("h264".to_owned()),
                tags: Default::default(),
            },
            MediaStream {
                stream_index: 3,
                kind: StreamKind::Subtitle,
                codec: Some("subrip".to_owned()),
                tags: Default::default(),
            },
            MediaStream {
                stream_index: 7,
                kind: StreamKind::Audio,
                codec: Some("opus".to_owned()),
                tags: Default::default(),
            },
            MediaStream {
                stream_index: 11,
                kind: StreamKind::Data,
                codec: Some("bin_data".to_owned()),
                tags: Default::default(),
            },
        ],
        video_streams: Vec::new(),
        audio_streams: vec![AudioStream {
            stream_index: 7,
            duration: None,
            codec: Some("opus".to_owned()),
            channels: Some(2),
            channel_layout: Some("stereo".to_owned()),
            title: Some("Commentary".to_owned()),
            language: Some("eng".to_owned()),
        }],
    }
}

#[test]
fn formats_own_extensions_and_muxers() {
    for (format, extension, muxer) in [
        (AudioExtractFormat::Original, "mka", "matroska"),
        (AudioExtractFormat::Aac, "m4a", "mp4"),
        (AudioExtractFormat::Mp3, "mp3", "mp3"),
        (AudioExtractFormat::Opus, "opus", "opus"),
        (AudioExtractFormat::Flac, "flac", "flac"),
        (AudioExtractFormat::Wav, "wav", "wav"),
    ] {
        assert_eq!(format.extension(), extension);
        assert_eq!(format.ffmpeg_muxer_name(), muxer);
    }
}

#[test]
fn sparse_absolute_audio_index_is_valid() {
    assert_eq!(
        validate_audio_extract_request(&request(AudioExtractFormat::Original, 7), &media()),
        Ok(())
    );
}

#[test]
fn unknown_absolute_index_is_rejected() {
    assert_eq!(
        validate_audio_extract_request(&request(AudioExtractFormat::Original, 9), &media()),
        Err(AudioExtractValidationError::UnknownStreamIndex { stream_index: 9 })
    );
}

#[test]
fn every_non_audio_stream_kind_is_rejected() {
    for (stream_index, kind) in [
        (0, StreamKind::Video),
        (3, StreamKind::Subtitle),
        (11, StreamKind::Data),
    ] {
        assert_eq!(
            validate_audio_extract_request(
                &request(AudioExtractFormat::Original, stream_index),
                &media(),
            ),
            Err(AudioExtractValidationError::StreamIsNotAudio { stream_index, kind })
        );
    }
}

#[test]
fn output_extension_must_match_selected_format() {
    for (format, expected) in [
        (AudioExtractFormat::Original, "mka"),
        (AudioExtractFormat::Aac, "m4a"),
        (AudioExtractFormat::Mp3, "mp3"),
        (AudioExtractFormat::Opus, "opus"),
        (AudioExtractFormat::Flac, "flac"),
        (AudioExtractFormat::Wav, "wav"),
    ] {
        let mut matching = request(format, 7);
        matching.output.set_extension(expected.to_uppercase());
        assert_eq!(validate_audio_extract_request(&matching, &media()), Ok(()));

        matching.output.set_extension("ac3");
        assert_eq!(
            validate_audio_extract_request(&matching, &media()),
            Err(AudioExtractValidationError::OutputExtensionMismatch {
                expected,
                actual: Some("ac3".to_owned()),
            })
        );
    }
}

#[test]
fn original_format_copies_only_the_selected_audio_stream() {
    assert_invocation(
        AudioExtractFormat::Original,
        &["-c:a", "copy", "-f", "matroska"],
    );
}

#[test]
fn aac_format_encodes_at_256k_and_maps_only_selected_audio() {
    assert_invocation(
        AudioExtractFormat::Aac,
        &["-c:a", "aac", "-b:a", "256k", "-f", "mp4"],
    );
}

#[test]
fn lossy_formats_encode_at_every_offered_bitrate() {
    for bitrate in AudioBitrate::ALL {
        let quality = AudioExtractQuality {
            aac: bitrate,
            mp3: bitrate,
            ..Default::default()
        };
        assert_encoder(AudioExtractFormat::Aac, quality, "aac", bitrate.kbps());
        assert_encoder(
            AudioExtractFormat::Mp3,
            quality,
            "libmp3lame",
            bitrate.kbps(),
        );
    }
    for opus in OpusBitrate::ALL {
        let quality = AudioExtractQuality {
            opus,
            ..Default::default()
        };
        assert_encoder(AudioExtractFormat::Opus, quality, "libopus", opus.kbps());
    }
}

fn assert_encoder(
    format: AudioExtractFormat,
    quality: AudioExtractQuality,
    encoder: &str,
    kbps: u16,
) {
    let mut request = request(format, 7);
    request.quality = quality;
    let args = build_audio_extract_invocation(&request, &AudioExtractMetadata::default()).args;
    assert!(args.windows(2).any(|pair| pair == ["-c:a", encoder]));
    assert!(
        args.windows(2)
            .any(|pair| pair[0] == "-b:a" && pair[1] == *format!("{kbps}k"))
    );
}

#[test]
fn wav_encodes_the_selected_depth_and_allows_large_files() {
    assert_invocation(
        AudioExtractFormat::Wav,
        &["-c:a", "pcm_s24le", "-rf64", "auto", "-f", "wav"],
    );
    let mut request = request(AudioExtractFormat::Wav, 7);
    request.quality.wav = WavBitDepth::Bits16;
    let args = build_audio_extract_invocation(&request, &AudioExtractMetadata::default()).args;
    assert!(args.windows(2).any(|pair| pair == ["-c:a", "pcm_s16le"]));
}

#[test]
fn mp3_and_opus_reject_layouts_their_encoders_cannot_keep() {
    use AudioExtractFormat::{Aac, Flac, Mp3, Opus, Original, Wav};
    for (channels, layout, mp3, opus) in [
        (Some(1), Some("mono"), true, true),
        (Some(2), Some("stereo"), true, true),
        (Some(2), None, true, true),
        (None, Some("stereo"), true, true),
        (Some(3), Some("3.0"), false, true),
        (Some(4), Some("quad"), false, true),
        (Some(5), Some("5.0"), false, true),
        (Some(6), Some("5.1"), false, true),
        (Some(7), Some("6.1"), false, true),
        (Some(8), Some("7.1"), false, true),
        (Some(3), Some("2.1"), false, false),
        (Some(4), Some("4.0"), false, false),
        (Some(6), Some("5.1(side)"), false, false),
        (Some(8), Some("7.1(wide)"), false, false),
        (Some(12), Some("7.1.4"), false, false),
        (Some(6), None, false, false),
        (None, None, false, false),
    ] {
        let mut media = media();
        media.audio_streams[0].channels = channels;
        media.audio_streams[0].channel_layout = layout.map(str::to_owned);
        for (format, accepted) in [
            (Mp3, mp3),
            (Opus, opus),
            (Original, true),
            (Aac, true),
            (Flac, true),
            (Wav, true),
        ] {
            assert_eq!(
                validate_audio_extract_request(&request(format, 7), &media).is_ok(),
                accepted,
                "{format:?} {channels:?} {layout:?}"
            );
        }
    }

    let mut media = media();
    media.audio_streams[0].channels = Some(6);
    media.audio_streams[0].channel_layout = Some("5.1(side)".to_owned());
    let error = validate_audio_extract_request(&request(Mp3, 7), &media).unwrap_err();
    assert_eq!(
        error.to_string(),
        "MP3 supports only mono and stereo, and this track is 5.1(side). Choose Original or WAV to keep every channel."
    );
}

#[test]
fn flac_format_encodes_flac_and_maps_only_selected_audio() {
    assert_invocation(AudioExtractFormat::Flac, &["-c:a", "flac", "-f", "flac"]);
}

#[test]
fn original_mka_preserves_selected_title_and_language_on_the_audio_stream() {
    let args = invocation_args(
        AudioExtractFormat::Original,
        &AudioExtractMetadata {
            title: Some("Director commentary".to_owned()),
            language: Some("eng".to_owned()),
        },
    );

    assert_metadata_pair(&args, "-metadata:s:a:0", "title=Director commentary");
    assert_metadata_pair(&args, "-metadata:s:a:0", "language=eng");
    assert!(
        !args
            .windows(2)
            .any(|pair| pair == ["-metadata", "title=Director commentary"])
    );
}

#[test]
fn aac_m4a_uses_standalone_title_and_stream_language() {
    let args = invocation_args(
        AudioExtractFormat::Aac,
        &AudioExtractMetadata {
            title: Some("Main program".to_owned()),
            language: Some("jpn".to_owned()),
        },
    );

    assert_metadata_pair(&args, "-metadata", "title=Main program");
    assert_metadata_pair(&args, "-metadata:s:a:0", "language=jpn");
    assert!(
        !args
            .windows(2)
            .any(|pair| pair == ["-metadata:s:a:0", "title=Main program"])
    );
}

#[test]
fn standalone_audio_formats_use_file_level_title_and_language() {
    for format in [
        AudioExtractFormat::Mp3,
        AudioExtractFormat::Opus,
        AudioExtractFormat::Flac,
        AudioExtractFormat::Wav,
    ] {
        let args = invocation_args(
            format,
            &AudioExtractMetadata {
                title: Some("Music".to_owned()),
                language: Some("deu".to_owned()),
            },
        );

        assert_metadata_pair(&args, "-metadata", "title=Music");
        assert_metadata_pair(&args, "-metadata", "language=deu");
    }
}

#[test]
fn missing_selected_metadata_is_not_fabricated_or_copied_from_the_container() {
    let args = invocation_args(
        AudioExtractFormat::Original,
        &AudioExtractMetadata::default(),
    );

    assert!(args.windows(2).any(|pair| pair == ["-map_metadata", "-1"]));
    assert!(
        !args.iter().any(|argument| {
            argument.starts_with("title=") || argument.starts_with("language=")
        })
    );
}

fn assert_invocation(format: AudioExtractFormat, required_pairs: &[&str]) {
    let request = request(format, 7);
    let args = invocation_args(format, &AudioExtractMetadata::default());

    assert_eq!(args[0], "-i");
    assert_eq!(args[1], "C:/media/source recording.mkv");
    assert_eq!(
        args.iter().filter(|argument| *argument == "-map").count(),
        1
    );
    assert!(args.windows(2).any(|pair| pair == ["-map", "0:7"]));
    assert!(!args.iter().any(|argument| {
        matches!(
            argument.as_str(),
            "0" | "0:0" | "0:3" | "0:11" | "0:v" | "0:s" | "0:d"
        )
    }));
    let (pairs, remainder) = required_pairs.as_chunks::<2>();
    assert!(remainder.is_empty(), "expected complete argument pairs");
    for pair in pairs {
        assert!(
            args.windows(2).any(|actual| actual == [pair[0], pair[1]]),
            "missing pair {pair:?} from {args:?}"
        );
    }
    if format != AudioExtractFormat::Aac {
        assert!(!args.iter().any(|argument| argument == "-b:a"));
    }
    assert!(args.windows(2).any(|pair| pair == ["-progress", "pipe:1"]));
    assert!(args.windows(2).any(|pair| pair == ["-map_metadata", "-1"]));
    assert!(args.iter().any(|argument| argument == "-nostats"));
    assert_eq!(args.last().unwrap(), &request.output.to_string_lossy());
}

fn invocation_args(format: AudioExtractFormat, metadata: &AudioExtractMetadata) -> Vec<String> {
    build_audio_extract_invocation(&request(format, 7), metadata)
        .args
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

fn assert_metadata_pair(args: &[String], option: &str, value: &str) {
    assert!(
        args.windows(2).any(|pair| pair == [option, value]),
        "missing {option} {value:?} from {args:?}"
    );
}
