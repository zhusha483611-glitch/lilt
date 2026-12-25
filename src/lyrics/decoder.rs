//! Decode compressed and encrypted lyric payloads into the shared lyric model.
//!
//! Formats with a Rust implementation are available on Desktop and Web. A
//! format without a known Rust algorithm must be handled by a host bridge;
//! this module never treats an encoded payload as already-decoded lyric text.

use base64::{Engine, engine::general_purpose::STANDARD};

use crate::lyrics::parse::{LyricsResult, parse_lrc, parse_qrc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// Already-decoded LRC text.
    Lrc,
    /// QQ QRC as hexadecimal ciphertext or already-decoded QRC/LRC text.
    Qrc,
    /// Kuwo response body as base64-encoded bytes; `lyricx` selects the
    /// endpoint's additional base64/XOR layer.
    Kuwo { lyricx: bool },
    /// KuGou base64 lyric content and the response's `contenttype` value.
    KugouKrc { content_type: u8 },
    /// Opaque KuGou QRC for a host-provided decoder bridge.
    KugouQrc,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Capability {
    Available,
    UnsupportedOnWeb,
    MissingNativeResource(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecodeError {
    EmptyPayload,
    InvalidPayload(String),
    UnsupportedFormat(Format),
    Unavailable(Capability),
    HostFailure(String),
}

pub trait Decoder {
    fn decode(&self, format: Format, payload: &str) -> Result<LyricsResult, DecodeError>;
}

pub fn decode_payload(format: Format, payload: &str) -> Result<LyricsResult, DecodeError> {
    if payload.trim().is_empty() {
        return Err(DecodeError::EmptyPayload);
    }

    match format {
        Format::Lrc => parse_lrc(Some(payload), None, None, &[])
            .ok_or_else(|| DecodeError::InvalidPayload("LRC has no timed lyric lines".into())),
        Format::Qrc => decode_qrc(payload),
        Format::KugouKrc { content_type } => {
            let text = crate::lyrics::providers::kugou::decode_krc_content(payload, content_type)
                .map_err(|error| DecodeError::InvalidPayload(error.to_string()))?;
            let result = crate::lyrics::parse::parse_krc(&text);
            ensure_renderable(result)
        }
        Format::Kuwo { lyricx } => {
            let raw = STANDARD.decode(payload.trim()).map_err(|error| {
                DecodeError::InvalidPayload(format!("Invalid Kuwo base64: {error}"))
            })?;
            let text = crate::lyrics::providers::kuwo::decode_lyric_payload(&raw, lyricx)
                .map_err(|error| DecodeError::InvalidPayload(error.to_string()))?;
            crate::lyrics::providers::kuwo::parse_lyric_text(&text)
                .ok_or_else(|| DecodeError::InvalidPayload("Kuwo lyric has no timed lines".into()))
        }
        Format::KugouQrc => Err(DecodeError::UnsupportedFormat(Format::KugouQrc)),
    }
}

pub fn decode_qq_qrc(
    lyric: &str,
    translation: Option<&str>,
    romanization: Option<&str>,
) -> Result<LyricsResult, DecodeError> {
    if lyric.trim().is_empty() {
        return Err(DecodeError::EmptyPayload);
    }

    let lyric = decode_qrc_text(lyric)?;
    let translation = translation
        .filter(|value| !value.trim().is_empty())
        .and_then(|value| decode_qrc_text(value).ok());
    let romanization = romanization
        .filter(|value| !value.trim().is_empty())
        .and_then(|value| decode_qrc_text(value).ok());

    let result = if lyric.contains("<Lyric_1")
        || lyric
            .lines()
            .any(|line| line.trim_start().starts_with('[') && line.contains(','))
    {
        parse_qrc(&lyric, translation.as_deref(), romanization.as_deref(), &[])
    } else {
        parse_lrc(
            Some(&lyric),
            translation.as_deref(),
            romanization.as_deref(),
            &[],
        )
        .ok_or_else(|| DecodeError::InvalidPayload("QQ lyric has no timed lines".into()))?
    };

    ensure_renderable(result)
}

fn decode_qrc(payload: &str) -> Result<LyricsResult, DecodeError> {
    decode_qq_qrc(payload, None, None)
}

fn decode_qrc_text(payload: &str) -> Result<String, DecodeError> {
    let value = payload.trim();
    if value.starts_with('[') || value.starts_with("<Lyric_1") {
        return Ok(value.to_owned());
    }

    let compact: String = value
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if compact.is_empty() || !compact.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DecodeError::InvalidPayload(
            "QQ QRC payload must be plaintext QRC/LRC or hexadecimal ciphertext".into(),
        ));
    }

    crate::lyrics::providers::qq::decrypt_qrc(&compact)
        .map_err(|error| DecodeError::InvalidPayload(error.to_string()))
}

fn ensure_renderable(result: LyricsResult) -> Result<LyricsResult, DecodeError> {
    if result.original.is_empty() {
        return Err(DecodeError::InvalidPayload(
            "Decoded lyric has no renderable lines".into(),
        ));
    }
    Ok(result)
}
