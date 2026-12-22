//! Read-only file and stream details for the source workspace.
use super::{audio_mix::channel_description, media_lifecycle::format_duration};
use ::media::media::model::{MediaFile, MediaStream, StreamKind, VideoStream};

const UNKNOWN: &str = "Unknown";

pub(super) struct MediaInfo {
    pub(super) file: [(&'static str, String); 4],
    pub(super) streams: Vec<StreamInfo>,
}

pub(super) struct StreamInfo {
    pub(super) index: u32,
    pub(super) kind: &'static str,
    pub(super) title: Option<String>,
    pub(super) summary: String,
}

impl MediaInfo {
    pub(super) fn new(media: &MediaFile) -> Self {
        let or_unknown = |value: Option<String>| value.unwrap_or_else(|| UNKNOWN.to_owned());
        let format = &media.format;
        let mut streams: Vec<_> = media.streams.iter().collect();
        streams.sort_by_key(|stream| stream.stream_index);
        Self {
            file: [
                ("Container", or_unknown(container(media))),
                ("Duration", or_unknown(media.duration.map(format_duration))),
                ("Size", or_unknown(format.size.map(format_size))),
                ("Bitrate", or_unknown(format.bit_rate.map(format_bit_rate))),
            ],
            streams: streams
                .into_iter()
                .map(|stream| StreamInfo::new(stream, media))
                .collect(),
        }
    }

    pub(super) fn copy_text(&self, file_name: &str) -> String {
        let file = self
            .file
            .iter()
            .map(|(label, value)| format!("{label}: {value}"));
        let streams = self.streams.iter().map(StreamInfo::description);
        [file_name.to_owned()]
            .into_iter()
            .chain(file)
            .chain(streams)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl StreamInfo {
    fn new(stream: &MediaStream, media: &MediaFile) -> Self {
        let mut parts = vec![
            known(stream.codec.as_deref())
                .filter(|codec| *codec != "unknown")
                .map_or_else(|| "Unknown codec".to_owned(), str::to_ascii_uppercase),
        ];
        let kind = match stream.kind {
            StreamKind::Video => {
                let video = media
                    .video_streams
                    .iter()
                    .find(|video| video.stream_index == stream.stream_index);
                parts.extend(video.into_iter().flat_map(video_details));
                // The probe lists attached pictures only in the stream inventory.
                if video.is_some() {
                    "Video"
                } else {
                    "Cover art"
                }
            }
            StreamKind::Audio => {
                let audio = media
                    .audio_streams
                    .iter()
                    .find(|audio| audio.stream_index == stream.stream_index);
                parts.extend(audio.and_then(channel_description));
                "Audio"
            }
            StreamKind::Subtitle => "Subtitle",
            StreamKind::Data => "Data",
            StreamKind::Attachment => "Attachment",
            StreamKind::Unknown => UNKNOWN,
        };
        if stream.kind != StreamKind::Video {
            // "und" is the tag for an undetermined language.
            parts.extend(
                known(stream.tags.language.as_deref())
                    .filter(|language| *language != "und")
                    .map(str::to_owned),
            );
        }
        Self {
            index: stream.stream_index,
            kind,
            // Tags can span lines; the row and the copied summary cannot.
            title: known(stream.tags.title.as_deref())
                .map(|title| title.split_whitespace().collect::<Vec<_>>().join(" ")),
            summary: parts.join(" · "),
        }
    }

    pub(super) fn description(&self) -> String {
        let title = self
            .title
            .as_ref()
            .map_or_else(String::new, |title| format!("{title} · "));
        format!(
            "Stream {} ({}): {title}{}",
            self.index, self.kind, self.summary
        )
    }
}

fn known(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// FFprobe describes every ISO media file as "QuickTime / MOV". Prefer the
/// file's own extension when it names the detected format.
fn container(media: &MediaFile) -> Option<String> {
    let names = media.format.name.as_deref();
    media
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| {
            names
                .into_iter()
                .flat_map(|names| names.split(','))
                .any(|name| name.eq_ignore_ascii_case(extension))
        })
        .map(str::to_ascii_uppercase)
        .or_else(|| media.format.long_name.clone())
        .or_else(|| names.map(str::to_owned))
}

fn video_details(video: &VideoStream) -> Vec<String> {
    let mut parts = Vec::new();
    if let (Some(width), Some(height)) = (video.width, video.height)
        && width > 0
        && height > 0
    {
        parts.push(format!("{width}×{height}"));
    }
    if let Some(rate) = video.frame_rate {
        let rate = f64::from(rate.numerator) / f64::from(rate.denominator);
        // Cover art reports its timebase here, such as 90000 fps.
        if rate <= 1_000. {
            let rate = format!("{rate:.2}");
            let rate = rate.trim_end_matches('0').trim_end_matches('.');
            parts.push(format!("{rate} fps"));
        }
    }
    let format = &video.format;
    parts.extend(format.pixel_format.clone());
    parts.extend(format.bit_depth.map(|depth| format!("{depth}-bit")));
    let mut color: Vec<_> = [
        &format.color_space,
        &format.color_primaries,
        &format.color_transfer,
    ]
    .into_iter()
    .filter_map(|value| value.as_deref())
    .collect();
    color.dedup();
    if !color.is_empty() {
        parts.push(color.join("/"));
    }
    parts.extend(format.color_range.as_deref().map(|range| match range {
        "tv" => "limited range".to_owned(),
        "pc" => "full range".to_owned(),
        range => format!("{range} range"),
    }));
    parts
}

/// Binary units with the labels Windows Explorer uses.
fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1024.;
    let mut unit = "KB";
    for next in ["MB", "GB", "TB"] {
        if value < 1024. {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    format!("{value:.1} {unit}")
}

fn format_bit_rate(bits: u64) -> String {
    if bits < 1_000_000 {
        format!("{} kbps", bits / 1_000)
    } else {
        format!("{:.1} Mbps", bits as f64 / 1_000_000.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::media::media::probe::parse_ffprobe_json;
    use std::path::Path;

    fn info(name: &str, json: &str) -> MediaInfo {
        MediaInfo::new(&parse_ffprobe_json(Path::new(name), json.as_bytes()).unwrap())
    }

    #[test]
    fn multi_track_source_lists_every_stream_in_index_order() {
        let info = info(
            "recording.mkv",
            r#"{"format":{"format_name":"matroska,webm","format_long_name":"Matroska / WebM",
                "duration":"151.2","size":"1610612736","bit_rate":"12400000"},
            "streams":[
                {"index":3,"codec_type":"subtitle","codec_name":"subrip",
                 "tags":{"title":"Signs","language":"eng"}},
                {"index":0,"codec_type":"video","codec_name":"hevc","width":3840,"height":2160,
                 "avg_frame_rate":"60000/1001","pix_fmt":"yuv420p10le","color_range":"tv",
                 "color_space":"bt2020nc","color_primaries":"bt2020","color_transfer":"smpte2084"},
                {"index":1,"codec_type":"audio","codec_name":"aac","channels":2,
                 "channel_layout":"stereo","tags":{"title":"Desktop\nAudio","language":"jpn"}},
                {"index":2,"codec_type":"audio","codec_name":"opus","channels":6,
                 "tags":{"language":"und"}},
                {"index":4,"codec_type":"attachment","codec_name":"ttf"},
                {"index":5,"codec_type":"data","codec_name":"unknown"},
                {"index":6}
            ]}"#,
        );
        assert_eq!(
            info.copy_text("recording.mkv").lines().collect::<Vec<_>>(),
            [
                "recording.mkv",
                "Container: Matroska / WebM",
                "Duration: 02:31",
                "Size: 1.5 GB",
                "Bitrate: 12.4 Mbps",
                "Stream 0 (Video): HEVC · 3840×2160 · 59.94 fps · yuv420p10le · 10-bit · bt2020nc/bt2020/smpte2084 · limited range",
                "Stream 1 (Audio): Desktop Audio · AAC · Stereo · jpn",
                "Stream 2 (Audio): OPUS · 6 ch",
                "Stream 3 (Subtitle): Signs · SUBRIP · eng",
                "Stream 4 (Attachment): TTF",
                "Stream 5 (Data): Unknown codec",
                "Stream 6 (Unknown): Unknown codec",
            ]
        );
    }

    #[test]
    fn video_only_source_omits_details_it_does_not_have() {
        let info = info(
            "clip.MP4",
            r#"{"format":{"format_name":"mov,mp4,m4a","format_long_name":"QuickTime / MOV"},
            "streams":[
                {"index":0,"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
                 "avg_frame_rate":"30/1","color_space":"bt709","color_primaries":"bt709",
                 "color_transfer":"bt709","color_range":"pc"},
                {"index":1,"codec_type":"video","codec_name":"png","avg_frame_rate":"0/0",
                 "r_frame_rate":"90000/1","disposition":{"attached_pic":1}}
            ]}"#,
        );
        assert_eq!(info.file[0].1, "MP4");
        assert_eq!(
            info.streams[0].summary,
            "H264 · 1920×1080 · 30 fps · bt709 · full range"
        );
        assert_eq!(info.streams[1].description(), "Stream 1 (Cover art): PNG");
    }

    #[test]
    fn missing_file_details_are_unknown() {
        let info = info("audio.bin", r#"{"streams":[]}"#);
        assert!(info.file.iter().all(|(_, value)| value == UNKNOWN));
        assert!(info.streams.is_empty());
    }

    #[test]
    fn audio_only_source_keeps_its_full_title() {
        let title = "Interview ".repeat(40);
        let info = info(
            "song.flac",
            &format!(
                r#"{{"format":{{"format_name":"flac","size":"900","bit_rate":"320400"}},
                "streams":[{{"index":0,"codec_type":"audio","codec_name":"flac","channels":1,
                "tags":{{"title":"{title}"}}}}]}}"#
            ),
        );
        assert_eq!(
            info.file.each_ref().map(|(_, value)| value.as_str()),
            ["FLAC", UNKNOWN, "900 bytes", "320 kbps"]
        );
        assert_eq!(info.streams[0].title.as_deref(), Some(title.trim()));
        assert_eq!(info.streams[0].summary, "FLAC · Mono");
    }
}
