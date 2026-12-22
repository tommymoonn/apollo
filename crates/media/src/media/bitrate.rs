/// Bitrates offered for AAC and MP3 output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioBitrate {
    Kbps128,
    Kbps192,
    Kbps256,
    Kbps320,
}

impl AudioBitrate {
    pub const ALL: [Self; 4] = [Self::Kbps128, Self::Kbps192, Self::Kbps256, Self::Kbps320];

    pub const fn kbps(self) -> u16 {
        match self {
            Self::Kbps128 => 128,
            Self::Kbps192 => 192,
            Self::Kbps256 => 256,
            Self::Kbps320 => 320,
        }
    }
}
