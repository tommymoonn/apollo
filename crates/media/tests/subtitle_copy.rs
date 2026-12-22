use std::{path::Path, process::Command};

use ::media::{
    audio_mix::{
        command::build_audio_mix_invocation,
        model::{AudioMixRequest, LoudnessNormalization, OutputContainer, SelectedAudioTrack},
        validation::validate_audio_mix_request,
    },
    media::{
        bitrate::AudioBitrate, container::MediaContainer, probe::probe_media, tools::MediaTools,
    },
    remux::{
        command::build_remux_invocation, model::RemuxRequest, validation::validate_remux_request,
    },
};

fn run(command: &mut Command) -> Vec<u8> {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn inventory(path: &Path, selector: &str) -> serde_json::Value {
    let data = run(Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            selector,
            "-show_entries",
            if selector == "a" {
                "stream=codec_name:stream_tags=language,title,handler_name:stream_disposition=default"
            } else {
                "stream=codec_name:stream_tags=language:packet=data_hash"
            },
            "-show_data_hash",
            "sha256",
            "-of",
            "json",
        ])
        .arg(path));
    serde_json::from_slice(&data).unwrap()
}

fn assert_preserved(input: &Path, output: &Path) {
    for selector in ["v:0", "s:0", "s:1"] {
        let original = inventory(input, selector);
        assert!(!original["packets"].as_array().unwrap().is_empty());
        assert_eq!(
            inventory(output, selector),
            original,
            "{selector} in {output:?}"
        );
    }
}

#[test]
#[ignore = "requires FFmpeg and FFprobe on PATH"]
fn real_mix_and_remux_preserve_subtitles_and_video() {
    let dir = tempfile::tempdir().unwrap();
    let captions = dir.path().join("source.srt");
    std::fs::write(&captions, "1\n00:00:00,100 --> 00:00:00,800\nHello\n\n").unwrap();
    let tools = MediaTools::new("ffmpeg", "ffprobe");
    for (container, first, second) in [
        (OutputContainer::Mp4, "mov_text", "mov_text"),
        (OutputContainer::Mkv, "srt", "ass"),
    ] {
        let ext = container.extension();
        let input = dir.path().join(format!("input.{ext}"));
        run(Command::new(&tools.ffmpeg)
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=1",
                "-i",
            ])
            .arg(&captions)
            .args([
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:s",
                "-map",
                "2:s",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-metadata:s:a:0",
                "title=Commentary",
                "-metadata:s:a:0",
                "language=eng",
                "-disposition:a:0",
                "default",
                "-c:s:0",
                first,
                "-c:s:1",
                second,
                "-metadata:s:s:0",
                "language=eng",
                "-metadata:s:s:1",
                "language=fra",
            ])
            .arg(&input));
        let source = probe_media(&tools, &input).unwrap();
        let mix = AudioMixRequest {
            input: input.clone(),
            output: dir.path().join(format!("mixed.{ext}")),
            container,
            selected_tracks: vec![SelectedAudioTrack::with_default_gain(1)],
            bitrate: AudioBitrate::Kbps320,
            keep_source_tracks: container == OutputContainer::Mkv,
            normalization: LoudnessNormalization::Off,
        };
        validate_audio_mix_request(&mix, &source).unwrap();
        run(Command::new(&tools.ffmpeg)
            .args(build_audio_mix_invocation(&mix, &source).unwrap().args));
        let other = match container {
            OutputContainer::Mp4 => OutputContainer::Mkv,
            OutputContainer::Mkv => OutputContainer::Mp4,
        };
        let override_mix = AudioMixRequest {
            output: dir.path().join(format!("override.{}", other.extension())),
            container: other,
            ..mix
        };
        assert!(!other.preserves_subtitles(&source));
        validate_audio_mix_request(&override_mix, &source).unwrap();
        run(Command::new(&tools.ffmpeg).args(
            build_audio_mix_invocation(&override_mix, &source)
                .unwrap()
                .args,
        ));
        assert_eq!(
            inventory(&override_mix.output, "v:0")["packets"],
            inventory(&input, "v:0")["packets"]
        );
        assert!(
            inventory(&override_mix.output, "s")["streams"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            inventory(&override_mix.output, "a")["streams"][0]["codec_name"],
            "aac"
        );
        assert_preserved(&input, &mix.output);
        if container == OutputContainer::Mkv {
            for (output, tag) in [
                (&mix.output, "title"),
                (&override_mix.output, "handler_name"),
            ] {
                let audio = inventory(output, "a");
                let streams = audio["streams"].as_array().unwrap();
                assert_eq!(streams.len(), 2);
                assert_eq!(streams[0]["tags"][tag], "Mixed Audio");
                assert_eq!(streams[0]["disposition"]["default"], 1);
                assert_eq!(streams[1]["tags"][tag], "Commentary");
                assert_eq!(streams[1]["tags"]["language"], "eng");
                assert_eq!(streams[1]["disposition"]["default"], 0);
                assert_eq!(
                    inventory(output, "a:1")["packets"],
                    inventory(&input, "a:0")["packets"]
                );
            }
            let remux = RemuxRequest {
                input,
                output: dir.path().join("remux.mkv"),
                container: MediaContainer::Matroska,
            };
            validate_remux_request(&remux, &source).unwrap();
            run(Command::new(&tools.ffmpeg).args(build_remux_invocation(&remux).args));
            assert_preserved(&remux.input, &remux.output);
        }
    }
}
