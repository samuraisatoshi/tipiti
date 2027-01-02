// Compression profiles, per-domain overrides, and strict policy resolution.
use std::collections::HashMap;
use tipiti_core::{ContentKind, DEFAULT_BLOCK_SIZE, LossyConfig};

pub const MIN_LEVEL: i32 = 1;
pub const MAX_LEVEL: i32 = 22;
pub const MIN_BLOCK_SIZE: usize = 64 * 1024;
pub const MAX_BLOCK_SIZE: usize = 128 * 1024 * 1024;
const NDJSON_DEFAULT_BLOCK: usize = 4 * 1024 * 1024;
const BIN_DEFAULT_BLOCK: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainType {
    Logs,
    Ndjson,
    Tensors,
    Video,
    Image,
    Audio,
    Binary,
    Generic,
}

impl DomainType {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "logs" | "log" => Ok(Self::Logs),
            "ndjson" | "jsonl" | "json" => Ok(Self::Ndjson),
            "tensors" | "tensor" | "ai" => Ok(Self::Tensors),
            "video" => Ok(Self::Video),
            "image" | "images" | "raw16" => Ok(Self::Image),
            "audio" | "pcm" => Ok(Self::Audio),
            "binary" | "bin" => Ok(Self::Binary),
            "generic" | "text" | "default" => Ok(Self::Generic),
            other => Err(format!(
                "unknown file type '{other}' (expected logs|ndjson|tensors|video|image|audio|binary|generic)"
            )),
        }
    }

    pub fn is_media(self) -> bool {
        matches!(self, Self::Video | Self::Image | Self::Audio)
    }

    pub fn from_content_kind(kind: ContentKind) -> Self {
        match kind {
            ContentKind::CloudLog => Self::Logs,
            ContentKind::StructuredNdjson => Self::Ndjson,
            ContentKind::RawVideoAvi | ContentKind::RawVideoMedia => Self::Video,
            ContentKind::Raw16Image | ContentKind::RawImage => Self::Image,
            ContentKind::PcmAudio => Self::Audio,
            ContentKind::Binary => Self::Binary,
            ContentKind::TextOrCode | ContentKind::PreCompressed => Self::Generic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Logs => "logs",
            Self::Ndjson => "ndjson",
            Self::Tensors => "tensors",
            Self::Video => "video",
            Self::Image => "image",
            Self::Audio => "audio",
            Self::Binary => "binary",
            Self::Generic => "generic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinProfile {
    Fast,
    Balanced,
    MaxStream,
    Archival,
    RandomDb,
    Ultra,
}

impl BuiltinProfile {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fast" => Ok(Self::Fast),
            "balanced" => Ok(Self::Balanced),
            "max-stream" | "max_stream" => Ok(Self::MaxStream),
            "archival" | "max" => Ok(Self::Archival),
            "random-db" | "random_db" | "db" => Ok(Self::RandomDb),
            "ultra" => Ok(Self::Ultra),
            other => Err(format!(
                "unknown profile '{other}' (expected fast|balanced|max-stream|archival|random-db|ultra)"
            )),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::MaxStream => "max-stream",
            Self::Archival => "archival",
            Self::RandomDb => "random-db",
            Self::Ultra => "ultra",
        }
    }

    pub fn default_level(self) -> i32 {
        match self {
            Self::Fast => 1,
            Self::Balanced => 3,
            Self::MaxStream => 15,
            Self::Archival => 19,
            Self::RandomDb => 1,
            Self::Ultra => 22,
        }
    }

    pub fn default_block_size(self) -> Option<usize> {
        match self {
            Self::Fast => Some(DEFAULT_BLOCK_SIZE),
            Self::Balanced => None,
            Self::MaxStream => Some(4 * 1024 * 1024),
            Self::Archival => Some(16 * 1024 * 1024),
            Self::RandomDb => Some(MIN_BLOCK_SIZE),
            Self::Ultra => Some(64 * 1024 * 1024),
        }
    }
}

pub fn validate_level(level: i32) -> Result<i32, String> {
    if !(MIN_LEVEL..=MAX_LEVEL).contains(&level) {
        return Err(format!(
            "compression level {level} out of range (expected {MIN_LEVEL}..={MAX_LEVEL})"
        ));
    }
    Ok(level)
}

pub fn validate_block_size(bytes: usize) -> Result<usize, String> {
    if !(MIN_BLOCK_SIZE..=MAX_BLOCK_SIZE).contains(&bytes) {
        return Err("block size out of range (expected 64K..=128M)".into());
    }
    Ok(bytes)
}

#[derive(Debug, Clone, Default)]
pub struct DomainRule {
    pub level: Option<i32>,
    pub block_size: Option<usize>,
    pub lossy: Option<LossyConfig>,
}

#[derive(Debug, Clone)]
pub struct ResolvedPolicy {
    pub level: i32,
    pub block_size: Option<usize>,
    pub lossy: LossyConfig,
}

impl ResolvedPolicy {
    pub fn effective_block_size(&self, domain: DomainType, page_size: usize) -> usize {
        let base = match self.block_size {
            Some(b) => b,
            None => match domain {
                DomainType::Ndjson => NDJSON_DEFAULT_BLOCK,
                DomainType::Binary => BIN_DEFAULT_BLOCK,
                _ => DEFAULT_BLOCK_SIZE,
            },
        };
        let cap = page_size.max(DEFAULT_BLOCK_SIZE);
        base.clamp(MIN_BLOCK_SIZE, cap)
    }

    pub fn media_quality(&self, domain: DomainType) -> Option<u8> {
        match domain {
            DomainType::Video => self.lossy.video_quality(),
            DomainType::Image => self.lossy.image_quality(),
            DomainType::Audio => self.lossy.audio_quality(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompressionPolicy {
    pub label: String,
    pub is_custom: bool,
    pub is_ultra: bool,
    pub base_level: i32,
    pub base_block_size: Option<usize>,
    pub base_lossy: LossyConfig,
    pub per_domain: HashMap<DomainType, DomainRule>,
    pub cli_level: Option<i32>,
    pub cli_block_size: Option<usize>,
    pub cli_lossy: Option<LossyConfig>,
}

impl Default for CompressionPolicy {
    fn default() -> Self {
        Self::from_builtin(BuiltinProfile::Balanced)
    }
}

impl CompressionPolicy {
    pub fn from_builtin(p: BuiltinProfile) -> Self {
        Self {
            label: p.label().to_string(),
            is_custom: p != BuiltinProfile::Balanced,
            is_ultra: p == BuiltinProfile::Ultra,
            base_level: p.default_level(),
            base_block_size: p.default_block_size(),
            base_lossy: LossyConfig::lossless(),
            per_domain: HashMap::new(),
            cli_level: None,
            cli_block_size: None,
            cli_lossy: None,
        }
    }

    pub fn resolve(&self, domain: DomainType) -> ResolvedPolicy {
        let rule = self.per_domain.get(&domain);
        let level = self
            .cli_level
            .or_else(|| rule.and_then(|r| r.level))
            .unwrap_or(self.base_level);
        let block_size = self
            .cli_block_size
            .or_else(|| rule.and_then(|r| r.block_size))
            .or(self.base_block_size);
        let lossy = if domain.is_media() && !self.is_ultra {
            self.cli_lossy
                .or_else(|| rule.and_then(|r| r.lossy))
                .unwrap_or(self.base_lossy)
        } else {
            LossyConfig::lossless()
        };
        ResolvedPolicy { level, block_size, lossy }
    }

    pub fn any_lossy_enabled(&self) -> bool {
        if self.is_ultra { return false; }
        if self.cli_lossy.is_some_and(|l| l.is_enabled()) || self.base_lossy.is_enabled() {
            return true;
        }
        self.per_domain.iter().any(|(d, r)| d.is_media() && r.lossy.is_some_and(|l| l.is_enabled()))
    }

    pub fn lossy_summary(&self) -> String {
        if let Some(l) = self.cli_lossy.filter(|l| l.is_enabled()) {
            return l.summary_label();
        }
        if self.base_lossy.is_enabled() {
            return self.base_lossy.summary_label();
        }
        let mut parts = Vec::new();
        for d in [DomainType::Video, DomainType::Image, DomainType::Audio] {
            if let Some(q) = self.resolve(d).media_quality(d) {
                parts.push(format!("{}:q{q}", d.label()));
            }
        }
        if parts.is_empty() { "lossless".into() } else { parts.join(",") }
    }

    pub fn show_profile_tag(&self) -> bool {
        self.is_custom || self.cli_level.is_some() || self.cli_block_size.is_some()
    }
}

