//! Host boundary for lyric formats that need an external native decoder.
//!
//! QQ QRC, Kuwo and encrypted KuGou KRC use the Rust implementations in
//! [`crate::lyrics::decoder`]. `KugouQrc` has no in-repository decoder and is
//! available only when Desktop supplies a real bridge. Web reports that
//! capability as unsupported rather than passing encoded bytes through.

use std::sync::Arc;

pub use crate::lyrics::decoder::Capability;
use crate::lyrics::decoder::{DecodeError, Decoder, Format, decode_payload};
use crate::lyrics::parse::{LyricsResult, parse_lrc, parse_qrc};

/// The host-side function that invokes a real native or IPC decoder.
///
/// This is an adapter contract, not a fake implementation: callers provide
/// the actual bridge (for example, a Desktop IPC handler backed by the native
/// resource). The decoder's output must be decoded lyric text.
pub trait NativeDecoderBridge: Send + Sync {
    fn decode(&self, format: Format, payload: &str) -> Result<String, String>;
}

impl<F> NativeDecoderBridge for F
where
    F: Fn(Format, &str) -> Result<String, String> + Send + Sync,
{
    fn decode(&self, format: Format, payload: &str) -> Result<String, String> {
        self(format, payload)
    }
}

pub struct NativeDecoder {
    bridge: Option<Arc<dyn NativeDecoderBridge>>,
    capability: Capability,
}

impl NativeDecoder {
    /// Creates a Desktop decoder backed by an available host bridge.
    pub fn new(bridge: impl NativeDecoderBridge + 'static) -> Self {
        Self {
            bridge: Some(Arc::new(bridge)),
            capability: Capability::Available,
        }
    }

    /// Records that the expected native resource is absent.
    pub fn missing_resource(path: impl Into<String>) -> Self {
        Self {
            bridge: None,
            capability: Capability::MissingNativeResource(path.into()),
        }
    }

    pub fn capability(&self, format: Format) -> Capability {
        if format == Format::KugouQrc {
            return self.capability.clone();
        }
        Capability::Available
    }
}

impl Decoder for NativeDecoder {
    fn decode(&self, format: Format, payload: &str) -> Result<LyricsResult, DecodeError> {
        if format != Format::KugouQrc {
            return decode_payload(format, payload);
        }

        if payload.trim().is_empty() {
            return Err(DecodeError::EmptyPayload);
        }

        let bridge = self
            .bridge
            .as_ref()
            .ok_or_else(|| DecodeError::Unavailable(self.capability.clone()))?;
        let text = bridge
            .decode(format, payload)
            .map_err(DecodeError::HostFailure)?;
        parse_qrc_host_text(&text)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WebDecoder;

impl WebDecoder {
    pub fn capability(&self, format: Format) -> Capability {
        if format == Format::KugouQrc {
            return Capability::UnsupportedOnWeb;
        }
        Capability::Available
    }
}

impl Decoder for WebDecoder {
    fn decode(&self, format: Format, payload: &str) -> Result<LyricsResult, DecodeError> {
        if format == Format::KugouQrc {
            return Err(DecodeError::Unavailable(Capability::UnsupportedOnWeb));
        }
        decode_payload(format, payload)
    }
}

#[derive(Clone, Copy)]
pub enum Host<'a> {
    Desktop(&'a NativeDecoder),
    Web,
}

impl<'a> Host<'a> {
    pub fn desktop(decoder: &'a NativeDecoder) -> Self {
        Self::Desktop(decoder)
    }

    pub fn web() -> Self {
        Self::Web
    }

    pub fn capability(self, format: Format) -> Capability {
        match self {
            Self::Desktop(decoder) => decoder.capability(format),
            Self::Web => WebDecoder.capability(format),
        }
    }

    pub fn decode(self, format: Format, payload: &str) -> Result<LyricsResult, DecodeError> {
        match self {
            Self::Desktop(decoder) => decoder.decode(format, payload),
            Self::Web => WebDecoder.decode(format, payload),
        }
    }
}

fn parse_qrc_host_text(text: &str) -> Result<LyricsResult, DecodeError> {
    let result = if text.contains("<Lyric_1")
        || text
            .lines()
            .any(|line| line.trim_start().starts_with('[') && line.contains(','))
    {
        parse_qrc(text, None, None, &[])
    } else {
        parse_lrc(Some(text), None, None, &[]).ok_or_else(|| {
            DecodeError::InvalidPayload("Native QRC has no timed lyric lines".into())
        })?
    };

    if result.original.is_empty() {
        return Err(DecodeError::InvalidPayload(
            "Native QRC has no renderable lyric lines".into(),
        ));
    }
    Ok(result)
}
