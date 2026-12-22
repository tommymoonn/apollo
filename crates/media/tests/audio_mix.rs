use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use ::media::{
    audio_mix::{
        command::{AudioMixCommandError, build_audio_mix_invocation},
        model::{
            AudioMixDefaults, AudioMixRequest, LoudnessNormalization, LoudnessTargets,
            OutputContainer, SelectedAudioTrack, TrackGain,
        },
        validation::{AudioMixValidationError, validate_audio_mix_request},
    },
    media::{
        bitrate::AudioBitrate,
        model::{AudioStream, MediaFile, MediaStream, StreamKind, VideoStream},
    },
};

static NEXT_TEMP_DIRECTORY: AtomicU64 = AtomicU64::new(0);

fn media(path: PathBuf) -> MediaFile {
    MediaFile {
        path,
        format: Default::default(),
        duration: Some(Duration::from_secs(30)),
        streams: Vec::new(),
        video_streams: vec![VideoStream {
            stream_index: 0,
            codec: Some("h264".to_owned()),
            width: Some(1920),
            height: Some(1080),
            frame_rate: None,
            format: Default::default(),
        }],
        audio_streams: vec![
            AudioStream {
                stream_index: 1,
                duration: None,
                codec: Some("aac".to_owned()),
                channels: Some(2),
                channel_layout: Some("stereo".to_owned()),
                title: Some("Desktop".to_owned()),
                language: Some("eng".to_owned()),
            },
            AudioStream {
                stream_index: 3,
                duration: None,
                codec: Some("aac".to_owned()),
                channels: Some(1),
                channel_layout: Some("mono".to_owned()),
                title: Some("Microphone".to_owned()),
                language: None,
            },
            AudioStream {
                stream_index: 7,
                duration: None,
                codec: Some("opus".to_owned()),
                channels: Some(2),
                channel_layout: Some("stereo".to_owned()),
                title: None,
                language: None,
            },
        ],
    }
}

fn valid_request(temp: &TestDirectory) -> AudioMixRequest {
    AudioMixRequest {
        input: temp.path().join("input.mkv"),
        output: temp.path().join("mixed.mp4"),
        selected_tracks: vec![default_track(1), default_track(7)],
        bitrate: AudioBitrate::Kbps320,
        keep_source_tracks: false,
        normalization: LoudnessNormalization::Off,
        container: OutputContainer::Mp4,
    }
}

fn track(stream_index: u32, gain_tenths_db: i16) -> SelectedAudioTrack {
    SelectedAudioTrack::new(stream_index, TrackGain::from_tenths_db(gain_tenths_db))
}

fn default_track(stream_index: u32) -> SelectedAudioTrack {
    SelectedAudioTrack::with_default_gain(stream_index)
}

fn loudness_targets(integrated: i16, true_peak: i16, range: i16) -> LoudnessTargets {
    LoudnessTargets::from_tenths(integrated, true_peak, range)
}

#[test]
fn valid_request_accepts_probed_non_contiguous_audio_stream_indexes() {
    let temp = TestDirectory::new();
    let request = valid_request(&temp);
    let media = media(request.input.clone());

    assert_eq!(validate_audio_mix_request(&request, &media), Ok(()));
}

#[test]
fn track_gain_defaults_to_zero_and_formats_integer_tenths() {
    assert_eq!(TrackGain::default(), TrackGain::ZERO);
    assert_eq!(TrackGain::default().tenths_db(), 0);
    assert_eq!(TrackGain::from_tenths_db(-600).to_string(), "-60.0dB");
    assert_eq!(TrackGain::from_tenths_db(-5).to_string(), "-0.5dB");
    assert_eq!(TrackGain::ZERO.to_string(), "0.0dB");
    assert_eq!(TrackGain::from_tenths_db(120).to_string(), "12.0dB");
}

#[test]
fn lower_and_upper_track_gain_bounds_are_accepted() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![
        SelectedAudioTrack::new(1, TrackGain::MIN),
        SelectedAudioTrack::new(7, TrackGain::MAX),
    ];
    let media = media(request.input.clone());

    assert_eq!(validate_audio_mix_request(&request, &media), Ok(()));
}

#[test]
fn track_gain_outside_each_bound_is_rejected() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    let media = media(request.input.clone());

    request.selected_tracks = vec![track(1, -601)];
    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::TrackGainOutOfRange {
            stream_index: 1,
            gain: TrackGain::from_tenths_db(-601),
        })
    );

    request.selected_tracks = vec![track(1, 121)];
    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::TrackGainOutOfRange {
            stream_index: 1,
            gain: TrackGain::from_tenths_db(121),
        })
    );
}

#[test]
fn normalization_and_target_defaults_match_the_domain_policy() {
    let targets = LoudnessTargets::default();

    assert_eq!(LoudnessNormalization::default(), LoudnessNormalization::Off);
    assert_eq!(targets.integrated_loudness_tenths(), -160);
    assert_eq!(targets.maximum_true_peak_tenths(), -15);
    assert_eq!(targets.loudness_range_tenths(), 110);
}

#[test]
fn loudness_target_lower_and_upper_bounds_are_accepted() {
    let temp = TestDirectory::new();
    let media_path = temp.path().join("input.mkv");
    let media = media(media_path);
    let mut request = valid_request(&temp);

    for targets in [
        loudness_targets(-700, -90, 10),
        loudness_targets(-50, 0, 500),
    ] {
        request.normalization = LoudnessNormalization::Enabled(targets);
        assert_eq!(validate_audio_mix_request(&request, &media), Ok(()));
    }
}

#[test]
fn each_loudness_target_rejects_values_outside_its_range() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    let media = media(request.input.clone());

    for (targets, expected) in [
        (
            loudness_targets(-701, -15, 110),
            AudioMixValidationError::IntegratedLoudnessOutOfRange,
        ),
        (
            loudness_targets(-49, -15, 110),
            AudioMixValidationError::IntegratedLoudnessOutOfRange,
        ),
        (
            loudness_targets(-160, -91, 110),
            AudioMixValidationError::MaximumTruePeakOutOfRange,
        ),
        (
            loudness_targets(-160, 1, 110),
            AudioMixValidationError::MaximumTruePeakOutOfRange,
        ),
        (
            loudness_targets(-160, -15, 9),
            AudioMixValidationError::LoudnessRangeOutOfRange,
        ),
        (
            loudness_targets(-160, -15, 501),
            AudioMixValidationError::LoudnessRangeOutOfRange,
        ),
    ] {
        request.normalization = LoudnessNormalization::Enabled(targets);
        assert_eq!(validate_audio_mix_request(&request, &media), Err(expected));
    }
}

#[test]
fn media_without_video_stream_is_rejected() {
    let temp = TestDirectory::new();
    let request = valid_request(&temp);
    let mut media = media(request.input.clone());
    media.video_streams.clear();

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::MissingVideoStream)
    );
}

#[test]
fn empty_audio_selection_is_rejected() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks.clear();
    let media = media(request.input.clone());

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::NoAudioStreamsSelected)
    );
}

#[test]
fn duplicate_selected_stream_is_rejected() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![default_track(3), default_track(3)];
    let media = media(request.input.clone());

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::DuplicateSelectedStream(3))
    );
}

#[test]
fn unknown_audio_stream_is_rejected() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![default_track(99)];
    let media = media(request.input.clone());

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::UnknownAudioStream(99))
    );
}

#[test]
fn numeric_video_stream_index_is_not_accepted_as_audio_selection() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![default_track(0)];
    let media = media(request.input.clone());

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::UnknownAudioStream(0))
    );
}

#[test]
fn wider_channel_layout_is_rejected_with_stream_specific_feedback() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![default_track(1)];
    let mut media = media(request.input.clone());
    media.audio_streams[0].channels = Some(6);
    media.audio_streams[0].channel_layout = Some("5.1".to_owned());

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::UnsupportedChannelLayout {
            stream_index: 1,
            channels: Some(6),
            channel_layout: Some("5.1".to_owned()),
        })
    );
}

#[test]
fn output_extension_must_match_selected_container() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.output = temp.path().join("mixed.mkv");
    let media = media(request.input.clone());

    assert_eq!(
        validate_audio_mix_request(&request, &media),
        Err(AudioMixValidationError::OutputExtensionMismatch {
            expected: "mp4",
            actual: Some("mkv".to_owned()),
        })
    );
}

#[test]
fn matching_output_extension_is_case_insensitive() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.output = temp.path().join("mixed.MP4");
    let media = media(request.input.clone());

    assert_eq!(validate_audio_mix_request(&request, &media), Ok(()));
}

#[test]
fn request_validation_defers_filesystem_checks_to_shared_destination_preflight() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    let media = media(request.input.clone());
    fs::write(&request.input, b"input").unwrap();
    let occupied = temp.path().join("occupied.mp4");
    let parent_file = temp.path().join("not-a-directory");
    fs::write(&occupied, b"occupied").unwrap();
    fs::write(&parent_file, b"occupied").unwrap();
    for output in [
        temp.path().join("missing/output.mp4"),
        parent_file.join("output.mp4"),
        occupied,
    ] {
        request.output = output;
        assert_eq!(
            validate_audio_mix_request(&request, &media),
            Ok(()),
            "{:?}",
            request.output
        );
    }
    request.container = OutputContainer::Mkv;
    request.output = request.input.clone();
    assert_eq!(validate_audio_mix_request(&request, &media), Ok(()));
}

struct TestDirectory {
    path: PathBuf,
}

impl TestDirectory {
    fn new() -> Self {
        let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "apollo-audio-mix-validation-{}-{sequence}",
            process::id()
        ));

        if path.exists() {
            fs::remove_dir_all(&path).expect("stale fixture directory should be removable");
        }
        fs::create_dir(&path).expect("fixture directory should be created");

        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn invocation_args(request: &AudioMixRequest, media: &MediaFile) -> Vec<String> {
    build_audio_mix_invocation(request, media)
        .expect("valid request should build an FFmpeg invocation")
        .args
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn option_values<'a>(args: &'a [String], option: &str) -> Vec<&'a str> {
    args.windows(2)
        .filter_map(|pair| (pair[0] == option).then_some(pair[1].as_str()))
        .collect()
}

// Validate the filter graph's connections as well as its media policy. The temporary
// label names are incidental; every produced label must be consumed by the next stage.
fn assert_mix_graph(args: &[String], tracks: &[(u32, &str)], layout: &str, final_filter: &str) {
    let filters = option_values(args, "-filter_complex");
    assert_eq!(filters.len(), 1);
    let stages: Vec<_> = filters[0].split(';').collect();
    assert_eq!(stages.len(), tracks.len() + 2);
    let mut labels = Vec::new();
    for (stage, (index, gain)) in stages.iter().zip(tracks) {
        let (body, label) = stage.rsplit_once('[').expect("volume output label");
        assert_eq!(
            body,
            format!("[0:{index}]volume={gain},aformat=channel_layouts={layout}")
        );
        let label = label.strip_suffix(']').expect("closing volume label");
        assert!(!label.is_empty() && !labels.contains(&label));
        labels.push(label);
    }
    let (body, label) = stages[tracks.len()]
        .rsplit_once('[')
        .expect("mix output label");
    let inputs: String = labels.iter().map(|label| format!("[{label}]")).collect();
    assert_eq!(
        body,
        format!(
            "{inputs}amix=inputs={}:duration=longest:normalize=0",
            tracks.len()
        )
    );
    let mix_label = label.strip_suffix(']').expect("closing mix label");
    assert!(!mix_label.is_empty() && !labels.contains(&mix_label));
    let (body, label) = stages[tracks.len() + 1]
        .rsplit_once('[')
        .expect("final output label");
    assert_eq!(body, format!("[{mix_label}]{final_filter}"));
    let output_label = label.strip_suffix(']').expect("closing output label");
    assert!(
        !output_label.is_empty() && output_label != mix_label && !labels.contains(&output_label)
    );
    let mapped = format!("[{output_label}]");
    assert_eq!(
        option_values(args, "-map")
            .iter()
            .filter(|&&value| value == mapped)
            .count(),
        1
    );
}

#[test]
fn mixing_preserves_stream_identity_gain_and_channel_policy() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    let mut media = media(request.input.clone());
    for (index, channels, layout) in [(9, 1, "mono"), (11, 2, "stereo")] {
        media.audio_streams.push(AudioStream {
            stream_index: index,
            duration: None,
            codec: Some("aac".into()),
            channels: Some(channels),
            channel_layout: Some(layout.into()),
            title: None,
            language: None,
        });
    }
    // Exercise one to four sparse streams, both track orders, two mono tracks,
    // and unchanged gain when the number of selected streams changes.
    type SelectionCase = (&'static [(u32, i16, &'static str)], &'static str);
    let cases: &[SelectionCase] = &[
        (&[(3, 0, "0.0dB")], "mono"),
        (&[(1, -60, "-6.0dB")], "stereo"),
        (&[(1, 0, "0.0dB"), (7, 0, "0.0dB")], "stereo"),
        (&[(3, 0, "0.0dB"), (1, 0, "0.0dB")], "stereo"),
        (&[(1, 0, "0.0dB"), (3, 0, "0.0dB")], "stereo"),
        (&[(3, 0, "0.0dB"), (9, 0, "0.0dB")], "mono"),
        (
            &[(7, 120, "12.0dB"), (1, -60, "-6.0dB"), (3, 0, "0.0dB")],
            "stereo",
        ),
        (
            &[
                (1, 0, "0.0dB"),
                (3, 0, "0.0dB"),
                (7, 0, "0.0dB"),
                (11, 0, "0.0dB"),
            ],
            "stereo",
        ),
    ];
    for (selection, layout) in cases {
        request.selected_tracks = selection
            .iter()
            .map(|&(index, gain, _)| track(index, gain))
            .collect();
        let expected: Vec<_> = selection
            .iter()
            .map(|&(index, _, gain)| (index, gain))
            .collect();
        assert_mix_graph(
            &invocation_args(&request, &media),
            &expected,
            layout,
            "alimiter=limit=0.95:level=0:latency=1",
        );
    }
}

#[test]
fn normalization_changes_only_the_final_filter_and_uses_selected_targets() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![track(1, -60), track(3, 25)];
    let media = media(request.input.clone());
    for (normalization, expected) in [
        (
            LoudnessNormalization::Off,
            "alimiter=limit=0.95:level=0:latency=1",
        ),
        (
            LoudnessNormalization::Enabled(LoudnessTargets::default()),
            "loudnorm=I=-16.0:TP=-1.5:LRA=11.0:linear=false",
        ),
        (
            LoudnessNormalization::Enabled(loudness_targets(-235, -7, 185)),
            "loudnorm=I=-23.5:TP=-0.7:LRA=18.5:linear=false",
        ),
    ] {
        request.normalization = normalization;
        assert_mix_graph(
            &invocation_args(&request, &media),
            &[(1, "-6.0dB"), (3, "2.5dB")],
            "stereo",
            expected,
        );
    }
}

#[test]
fn mp4_copies_only_supported_subtitles_in_probe_order() {
    let temp = TestDirectory::new();
    let request = valid_request(&temp);
    let mut source = media(request.input.clone());
    source
        .streams
        .extend([subtitle(12, "mov_text"), subtitle(8, "mov_text")]);
    validate_audio_mix_request(&request, &source).unwrap();
    let args = invocation_args(&request, &source);
    let filter = option_values(&args, "-filter_complex")[0];
    let mixed = &filter[filter.rfind('[').unwrap()..];
    assert_eq!(option_values(&args, "-map"), ["0:0", mixed, "0:12", "0:8"]);
    assert_eq!(option_values(&args, "-c:s"), ["copy"]);
    assert!(request.container.preserves_subtitles(&source));
    for codec in ["subrip", "ass", "hdmv_pgs_subtitle"] {
        source.streams.insert(1, subtitle(15, codec));
        assert!(!request.container.preserves_subtitles(&source));
        validate_audio_mix_request(&request, &source).unwrap();
        let args = invocation_args(&request, &source);
        assert_eq!(option_values(&args, "-map"), ["0:0", mixed, "0:12", "0:8"]);
        source.streams.remove(1);
    }
}

fn subtitle(stream_index: u32, codec: &str) -> MediaStream {
    MediaStream {
        stream_index,
        kind: StreamKind::Subtitle,
        codec: Some(codec.to_owned()),
        tags: Default::default(),
    }
}

#[test]
fn mp4_without_subtitles_maps_only_primary_video_and_mixed_audio() {
    let temp = TestDirectory::new();
    let request = valid_request(&temp);
    let mut media = media(request.input.clone());
    media.video_streams[0].stream_index = 5;
    media.video_streams.push(VideoStream {
        stream_index: 9,
        codec: Some("mjpeg".to_owned()),
        width: Some(640),
        height: Some(480),
        frame_rate: None,
        format: Default::default(),
    });
    let args = invocation_args(&request, &media);

    let filter = option_values(&args, "-filter_complex")[0];
    let mixed = &filter[filter.rfind('[').expect("mixed output label")..];
    assert_eq!(option_values(&args, "-map"), vec!["0:5", mixed]);
    assert_eq!(option_values(&args, "-c:v"), vec!["copy"]);
    assert_eq!(option_values(&args, "-map_metadata"), vec!["0"]);
    assert_eq!(option_values(&args, "-map_chapters"), vec!["0"]);
}

#[test]
fn mkv_defers_optional_attachments_until_after_mixed_audio() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.container = OutputContainer::Mkv;
    request.output = temp.path().join("mixed.mkv");
    let mut media = media(request.input.clone());
    media.streams.extend([
        subtitle(8, "ass"),
        subtitle(12, "subrip"),
        subtitle(15, "hdmv_pgs_subtitle"),
    ]);
    validate_audio_mix_request(&request, &media).unwrap();
    let args = invocation_args(&request, &media);

    let filter = option_values(&args, "-filter_complex")[0];
    let mixed = &filter[filter.rfind('[').expect("mixed output label")..];
    assert_eq!(
        option_values(&args, "-map"),
        vec!["0", "-0:a", "-0:t?", mixed, "0:t?"]
    );
    assert_eq!(option_values(&args, "-c"), vec!["copy"]);
    assert_eq!(option_values(&args, "-c:v"), vec!["copy"]);
    assert_eq!(option_values(&args, "-map_metadata"), vec!["0"]);
    assert_eq!(option_values(&args, "-map_chapters"), vec!["0"]);
}

#[test]
fn keeping_originals_copies_even_unselected_tracks_in_probe_order() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![default_track(1)];
    let mut source = media(request.input.clone());
    let template = source.audio_streams[0].clone();
    source.audio_streams.clear();
    for count in 1..=8 {
        source.audio_streams.push(AudioStream {
            stream_index: count * 2 - 1,
            ..template.clone()
        });
        for container in [OutputContainer::Mp4, OutputContainer::Mkv] {
            request.container = container;
            request.output = temp
                .path()
                .join("mixed")
                .with_extension(container.extension());
            request.keep_source_tracks = false;
            let off = invocation_args(&request, &source);
            let maps = option_values(&off, "-map");
            for track in &source.audio_streams {
                assert!(!maps.contains(&format!("0:{}", track.stream_index).as_str()));
            }
            request.keep_source_tracks = true;
            validate_audio_mix_request(&request, &source).unwrap();
            let args = invocation_args(&request, &source);
            assert_eq!(option_values(&args, "-disposition:a:0"), ["default"]);
            let kept = option_values(&args, "-map");
            assert_eq!(kept.len(), maps.len() + source.audio_streams.len());
            for (i, track) in source.audio_streams.iter().enumerate() {
                assert_eq!(kept[maps.len() + i], format!("0:{}", track.stream_index));
                assert_eq!(option_values(&args, &format!("-c:a:{}", i + 1)), ["copy"]);
                assert_eq!(
                    option_values(&args, &format!("-disposition:a:{}", i + 1)),
                    ["-default"]
                );
            }
        }
    }
}

#[test]
fn incompatible_unselected_audio_blocks_only_mp4_with_originals() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    request.selected_tracks = vec![default_track(1)];
    let mut source = media(request.input.clone());
    source.audio_streams[1].codec = Some("pcm_f32le".into());
    validate_audio_mix_request(&request, &source).unwrap();
    request.keep_source_tracks = true;
    assert_eq!(
        validate_audio_mix_request(&request, &source),
        Err(AudioMixValidationError::IncompatibleMp4Audio(
            source.audio_streams[1].stream_index
        ))
    );
    request.container = OutputContainer::Mkv;
    request.output.set_extension("mkv");
    validate_audio_mix_request(&request, &source).unwrap();
}

#[test]
fn mixed_audio_encoding_and_metadata_policy_is_explicit_for_both_containers() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    let media = media(request.input.clone());

    for bitrate in AudioBitrate::ALL {
        request.bitrate = bitrate;
        assert_eq!(
            option_values(&invocation_args(&request, &media), "-b:a:0"),
            vec![format!("{}k", bitrate.kbps())]
        );
    }
    request.bitrate = AudioMixDefaults::default().bitrate;
    let mp4_args = invocation_args(&request, &media);
    assert_eq!(option_values(&mp4_args, "-c:a:0"), vec!["aac"]);
    assert_eq!(option_values(&mp4_args, "-b:a:0"), vec!["320k"]);
    assert_eq!(option_values(&mp4_args, "-ar:a:0"), vec!["48000"]);
    assert_eq!(
        option_values(&mp4_args, "-metadata:s:a:0"),
        vec!["title=Mixed Audio"]
    );

    request.container = OutputContainer::Mkv;
    request.output = temp.path().join("mixed.mkv");
    let mkv_args = invocation_args(&request, &media);
    assert_eq!(option_values(&mkv_args, "-c:a:0"), vec!["aac"]);
    assert_eq!(option_values(&mkv_args, "-b:a:0"), vec!["320k"]);
    assert_eq!(option_values(&mkv_args, "-ar:a:0"), vec!["48000"]);
    assert_eq!(
        option_values(&mkv_args, "-metadata:s:a:0"),
        vec!["title=Mixed Audio"]
    );
}

#[test]
fn command_enables_machine_readable_progress_on_stdout() {
    let temp = TestDirectory::new();
    let request = valid_request(&temp);
    let media = media(request.input.clone());
    let args = invocation_args(&request, &media);
    let output = request.output.to_string_lossy().into_owned();

    assert_eq!(option_values(&args, "-progress"), vec!["pipe:1"]);
    assert!(args.iter().any(|arg| arg == "-nostats"));
    assert_eq!(args.last(), Some(&output));
}

#[test]
fn input_and_output_paths_with_spaces_remain_individual_arguments() {
    let temp = TestDirectory::new();
    let request = AudioMixRequest {
        input: temp.path().join("source video with spaces.mkv"),
        output: temp.path().join("mixed output with spaces.mp4"),
        selected_tracks: vec![default_track(1), default_track(3)],
        bitrate: AudioBitrate::Kbps320,
        keep_source_tracks: false,
        normalization: LoudnessNormalization::Off,
        container: OutputContainer::Mp4,
    };
    let media = media(request.input.clone());
    let invocation = build_audio_mix_invocation(&request, &media)
        .expect("valid request should build an FFmpeg invocation");

    assert_eq!(invocation.args[0], "-i");
    assert_eq!(invocation.args[1], request.input.as_os_str());
    assert_eq!(
        invocation.args.last().map(OsString::as_os_str),
        Some(request.output.as_os_str())
    );
    assert_eq!(
        invocation
            .args
            .iter()
            .filter(|arg| arg.as_os_str() == request.input.as_os_str())
            .count(),
        1
    );
    assert_eq!(
        invocation
            .args
            .iter()
            .filter(|arg| arg.as_os_str() == request.output.as_os_str())
            .count(),
        1
    );
}

#[test]
fn command_builder_rejects_missing_structural_inputs_without_revalidating_request() {
    let temp = TestDirectory::new();
    let mut request = valid_request(&temp);
    let mut media = media(request.input.clone());
    media.video_streams.clear();

    assert_eq!(
        build_audio_mix_invocation(&request, &media),
        Err(AudioMixCommandError::MissingVideoStream)
    );

    request.selected_tracks.clear();
    media.video_streams.push(VideoStream {
        stream_index: 0,
        codec: Some("h264".to_owned()),
        width: Some(1920),
        height: Some(1080),
        frame_rate: None,
        format: Default::default(),
    });
    assert_eq!(
        build_audio_mix_invocation(&request, &media),
        Err(AudioMixCommandError::NoAudioStreamsSelected)
    );
}
