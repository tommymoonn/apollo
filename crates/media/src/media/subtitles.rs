use std::ffi::OsString;

use super::{
    container::MediaContainer,
    model::{MediaFile, MediaStream, StreamKind},
};

impl MediaFile {
    fn subtitles(&self) -> impl Iterator<Item = &MediaStream> {
        self.streams
            .iter()
            .filter(|s| s.kind == StreamKind::Subtitle)
    }

    pub(crate) fn first_incompatible_subtitle(
        &self,
        container: MediaContainer,
    ) -> Option<&MediaStream> {
        self.subtitles()
            .find(|stream| !container.is_stream_copy_compatible(stream))
    }

    pub(crate) fn append_subtitle_copy(&self, args: &mut Vec<OsString>, container: MediaContainer) {
        // MKV starts with all source streams mapped. MP4 starts with none of the subtitles.
        let mut copied = false;
        for stream in self.subtitles() {
            let prefix = match (container, container.is_stream_copy_compatible(stream)) {
                (MediaContainer::Mp4, true) => {
                    copied = true;
                    "0"
                }
                (MediaContainer::Matroska, false) => "-0",
                _ => continue,
            };
            args.extend([
                OsString::from("-map"),
                format!("{prefix}:{}", stream.stream_index).into(),
            ]);
        }
        if copied {
            args.extend([OsString::from("-c:s"), OsString::from("copy")]);
        }
    }
}
