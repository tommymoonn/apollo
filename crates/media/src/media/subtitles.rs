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

    pub fn first_incompatible_subtitle(&self, container: MediaContainer) -> Option<&MediaStream> {
        self.subtitles()
            .find(|stream| !container.is_stream_copy_compatible(stream))
    }

    pub(crate) fn append_subtitle_copy(&self, args: &mut Vec<OsString>, container: MediaContainer) {
        // Audio Mix starts MKV with all streams mapped, so only remove incompatible ones.
        if container == MediaContainer::Matroska {
            for stream in self
                .subtitles()
                .filter(|s| !container.is_stream_copy_compatible(s))
            {
                args.extend([
                    OsString::from("-map"),
                    format!("-0:{}", stream.stream_index).into(),
                ]);
            }
        } else {
            self.map_compatible_subtitles(args, container);
        }
    }

    pub(crate) fn map_compatible_subtitles(
        &self,
        args: &mut Vec<OsString>,
        container: MediaContainer,
    ) {
        let mut copied = false;
        for stream in self
            .subtitles()
            .filter(|s| container.is_stream_copy_compatible(s))
        {
            copied = true;
            args.extend([
                OsString::from("-map"),
                format!("0:{}", stream.stream_index).into(),
            ]);
        }
        if copied {
            args.extend([OsString::from("-c:s"), OsString::from("copy")]);
        }
    }
}
