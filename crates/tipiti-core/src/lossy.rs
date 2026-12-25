// Opt-in lossy quality presets, domain scope filters, and DCT scale mapping.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossyPreset {
    Near,
    High,
    Balanced,
    Streaming,
}

impl LossyPreset {
    pub fn default_quality(self) -> u8 {
        match self {
            Self::Near => 92,
            Self::High => 82,
            Self::Balanced => 68,
            Self::Streaming => 52,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Near => "near",
            Self::High => "high",
            Self::Balanced => "balanced",
            Self::Streaming => "streaming",
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "near" => Ok(Self::Near),
            "high" => Ok(Self::High),
            "balanced" => Ok(Self::Balanced),
            "streaming" => Ok(Self::Streaming),
            other => Err(format!("unknown --lossy preset '{other}' (expected near|high|balanced|streaming)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LossyScope {
    #[default]
    All,
    Video,
    Image,
    Audio,
}

impl LossyScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Video => "video",
            Self::Image => "image",
            Self::Audio => "audio",
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "video" => Ok(Self::Video),
            "image" => Ok(Self::Image),
            "audio" => Ok(Self::Audio),
            other => Err(format!("unknown --lossy-scope '{other}' (expected all|video|image|audio)")),
        }
    }

    pub fn allows_video(self) -> bool {
        matches!(self, Self::All | Self::Video)
    }

    pub fn allows_image(self) -> bool {
        matches!(self, Self::All | Self::Image)
    }

    pub fn allows_audio(self) -> bool {
        matches!(self, Self::All | Self::Audio)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LossyConfig {
    pub quality: Option<u8>,
    pub scope: LossyScope,
}

impl LossyConfig {
    pub fn lossless() -> Self {
        Self { quality: None, scope: LossyScope::All }
    }

    pub fn from_preset(preset: LossyPreset, scope: LossyScope) -> Self {
        Self { quality: Some(preset.default_quality()), scope }
    }

    /// Parses numeric quality 1..=99 as lossy, 100 as lossless, rejecting 0 or >100.
    pub fn from_quality(q: u8, scope: LossyScope) -> Result<Self, String> {
        match q {
            1..=99 => Ok(Self { quality: Some(q), scope }),
            100 => Ok(Self::lossless()),
            _ => Err(format!("invalid --quality {q} (expected 1..=100; 100 = lossless)")),
        }
    }

    pub fn is_enabled(self) -> bool {
        self.quality.is_some()
    }

    pub fn video_quality(self) -> Option<u8> {
        self.quality.filter(|_| self.scope.allows_video())
    }

    pub fn image_quality(self) -> Option<u8> {
        self.quality.filter(|_| self.scope.allows_image())
    }

    pub fn audio_quality(self) -> Option<u8> {
        self.quality.filter(|_| self.scope.allows_audio())
    }

    pub fn summary_label(self) -> String {
        match self.quality {
            Some(q) => format!("q{q}(scope={})", self.scope.label()),
            None => "lossless".into(),
        }
    }
}

/// Piecewise linear monotonic mapping from quality 1..=99 to HEVC-T8 quantization scale.
pub fn quality_to_dct_scale(q: u8) -> f64 {
    const ANCHORS: [(f64, f64); 6] = [
        (1.0, 12.00),
        (52.0, 3.50),
        (68.0, 2.00),
        (82.0, 1.00),
        (92.0, 0.50),
        (99.0, 0.25),
    ];
    let qf = (q.clamp(1, 99)) as f64;
    for win in ANCHORS.windows(2) {
        let (q0, s0) = win[0];
        let (q1, s1) = win[1];
        if qf <= q1 {
            let t = (qf - q0) / (q1 - q0);
            return s0 + t * (s1 - s0);
        }
    }
    ANCHORS[5].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_presets_quality_and_scope() {
        assert_eq!(LossyPreset::parse("NEAR").unwrap().default_quality(), 92);
        assert_eq!(LossyPreset::parse("high").unwrap().default_quality(), 82);
        assert_eq!(LossyPreset::parse("balanced").unwrap().default_quality(), 68);
        assert_eq!(LossyPreset::parse("Streaming").unwrap().default_quality(), 52);
        assert!(LossyPreset::parse("ultra").is_err());

        assert!(!LossyConfig::from_quality(100, LossyScope::All).unwrap().is_enabled());
        assert!(LossyConfig::from_quality(0, LossyScope::All).is_err());
        assert!(LossyConfig::from_quality(101, LossyScope::All).is_err());

        let v = LossyConfig::from_preset(LossyPreset::Balanced, LossyScope::Video);
        assert_eq!(v.video_quality(), Some(68));
        assert_eq!(v.image_quality(), None);
        assert_eq!(v.audio_quality(), None);
        assert_eq!(v.summary_label(), "q68(scope=video)");

        let a = LossyConfig::from_preset(LossyPreset::High, LossyScope::Audio);
        assert_eq!(a.audio_quality(), Some(82));
        assert_eq!(a.video_quality(), None);
        assert_eq!(LossyScope::parse("IMAGE").unwrap(), LossyScope::Image);
        assert!(LossyScope::parse("logs").is_err());
    }

    #[test]
    fn test_dct_scale_anchors_and_monotonic() {
        let eq = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(eq(quality_to_dct_scale(99), 0.25));
        assert!(eq(quality_to_dct_scale(92), 0.50));
        assert!(eq(quality_to_dct_scale(82), 1.00));
        assert!(eq(quality_to_dct_scale(68), 2.00));
        assert!(eq(quality_to_dct_scale(52), 3.50));
        assert!(eq(quality_to_dct_scale(1), 12.00));

        let mut prev = quality_to_dct_scale(1);
        for q in 2..=99u8 {
            let cur = quality_to_dct_scale(q);
            assert!(cur < prev, "scale must strictly decrease: q={q} cur={cur} prev={prev}");
            prev = cur;
        }
    }
}
