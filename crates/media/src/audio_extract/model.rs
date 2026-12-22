use std::path::PathBuf;

use crate::media::{bitrate::AudioBitrate, model::AudioStream};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioExtractFormat {
    Original,
    Aac,
    Mp3,
    Opus,
    Flac,
    Wav,
}

impl AudioExtractFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Original => "mka",
            Self::Aac => "m4a",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::Flac => "flac",
            Self::Wav => "wav",
        }
    }

    pub const fn ffmpeg_muxer_name(self) -> &'static str {
        match self {
            Self::Original => "matroska",
            Self::Aac => "mp4",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::Flac => "flac",
            Self::Wav => "wav",
        }
    }
}

/// Opus has its own range: libopus rejects more than 256 kbps for mono audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpusBitrate {
    Kbps96,
    Kbps128,
    Kbps160,
    Kbps192,
    Kbps256,
}

impl OpusBitrate {
    pub const ALL: [Self; 5] = [
        Self::Kbps96,
        Self::Kbps128,
        Self::Kbps160,
        Self::Kbps192,
        Self::Kbps256,
    ];

    pub const fn kbps(self) -> u16 {
        match self {
            Self::Kbps96 => 96,
            Self::Kbps128 => 128,
            Self::Kbps160 => 160,
            Self::Kbps192 => 192,
            Self::Kbps256 => 256,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WavBitDepth {
    Bits16,
    Bits24,
}

impl WavBitDepth {
    pub const ALL: [Self; 2] = [Self::Bits16, Self::Bits24];

    pub const fn bits(self) -> u8 {
        match self {
            Self::Bits16 => 16,
            Self::Bits24 => 24,
        }
    }
}

/// One remembered choice per format, so switching formats never discards another's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioExtractQuality {
    pub aac: AudioBitrate,
    pub mp3: AudioBitrate,
    pub opus: OpusBitrate,
    pub wav: WavBitDepth,
}

impl Default for AudioExtractQuality {
    fn default() -> Self {
        Self {
            aac: AudioBitrate::Kbps256,
            mp3: AudioBitrate::Kbps256,
            opus: OpusBitrate::Kbps160,
            wav: WavBitDepth::Bits24,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioExtractDefaults {
    pub format: AudioExtractFormat,
    pub quality: AudioExtractQuality,
}

impl Default for AudioExtractDefaults {
    fn default() -> Self {
        Self {
            format: AudioExtractFormat::Original,
            quality: AudioExtractQuality::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioExtractRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub audio_stream_index: u32,
    pub format: AudioExtractFormat,
    pub quality: AudioExtractQuality,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioExtractMetadata {
    pub title: Option<String>,
    pub language: Option<String>,
}

impl From<&AudioStream> for AudioExtractMetadata {
    fn from(stream: &AudioStream) -> Self {
        Self {
            title: stream.title.clone(),
            language: stream.language.clone(),
        }
    }
}
