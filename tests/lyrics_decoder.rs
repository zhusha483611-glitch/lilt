use lilt::lyrics::decoder::{DecodeError, Decoder, Format, decode_payload, decode_qq_qrc};
use lilt::lyrics::decoder_host::{Capability, Host, NativeDecoder, WebDecoder};

const QQ_QRC: &str = include_str!("fixtures/lyrics_decoder/qq-qrc-hex.txt");
const KUGOU_KRC: &str = include_str!("fixtures/lyrics_decoder/kugou-krc-base64.txt");
const KUWO_GB18030: &str = include_str!("fixtures/lyrics_decoder/kuwo-gb18030-base64.txt");
const KUWO_LYRICX: &str = include_str!("fixtures/lyrics_decoder/kuwo-lyricx-base64.txt");

#[test]
fn decodes_real_qrc_and_krc_fixtures_to_renderable_lyrics() {
    let qq = decode_payload(Format::Qrc, QQ_QRC.trim()).unwrap();
    assert_eq!(qq.original[0].words[0].text, "Hello");
    assert_eq!(qq.original[0].words[1].text, "world");

    let kugou = decode_payload(Format::KugouKrc { content_type: 0 }, KUGOU_KRC.trim()).unwrap();
    assert_eq!(kugou.tags["ar"], "Fixture");
    assert_eq!(kugou.original[0].words[0].text, "Hel");
    assert_eq!(kugou.original[0].words[1].text, "lo");
}

#[test]
fn decodes_kuwo_payloads_including_lyricx() {
    let kuwo = decode_payload(Format::Kuwo { lyricx: false }, KUWO_GB18030.trim()).unwrap();
    assert_eq!(kuwo.original[0].words[0].text, "你好");

    let lyricx = decode_payload(Format::Kuwo { lyricx: true }, KUWO_LYRICX.trim()).unwrap();
    assert_eq!(lyricx.original[0].words[0].text, "Lyricx");
}

#[test]
fn malformed_and_empty_payloads_are_not_successful_decodes() {
    assert!(matches!(
        decode_payload(Format::Qrc, "not-hex"),
        Err(DecodeError::InvalidPayload(_))
    ));
    assert!(matches!(
        decode_payload(Format::KugouKrc { content_type: 0 }, "%%%"),
        Err(DecodeError::InvalidPayload(_))
    ));
    assert_eq!(
        decode_payload(Format::Qrc, "").unwrap_err(),
        DecodeError::EmptyPayload
    );
    assert!(matches!(
        decode_payload(Format::Qrc, "0000000000000000"),
        Err(DecodeError::InvalidPayload(_))
    ));
    assert!(matches!(
        decode_payload(Format::KugouQrc, "encoded"),
        Err(DecodeError::UnsupportedFormat(Format::KugouQrc))
    ));
}

#[test]
fn invalid_optional_qrc_tracks_do_not_discard_original_lyrics() {
    let lyrics = decode_qq_qrc(QQ_QRC.trim(), Some("invalid optional ciphertext"), None).unwrap();

    assert_eq!(lyrics.original[0].words[0].text, "Hello");
    assert!(lyrics.translated.is_none());
}

#[test]
fn rust_fallback_works_without_qrc_native_resource_and_native_only_format_is_explicit() {
    let missing_qrc_native = NativeDecoder::missing_resource("build/Release/qrc_decode.node");
    assert_eq!(
        missing_qrc_native.capability(Format::Qrc),
        Capability::Available
    );
    assert_eq!(
        missing_qrc_native
            .decode(Format::Qrc, QQ_QRC.trim())
            .unwrap()
            .original[0]
            .words[0]
            .text,
        "Hello"
    );

    let missing_kugou_qrc = NativeDecoder::missing_resource("build/Release/kugou_qrc_decode.node");
    assert_eq!(
        missing_kugou_qrc.decode(Format::KugouQrc, "encoded"),
        Err(DecodeError::Unavailable(Capability::MissingNativeResource(
            "build/Release/kugou_qrc_decode.node".into()
        )))
    );

    let host = Host::desktop(&missing_kugou_qrc);
    assert_eq!(
        host.capability(Format::KugouQrc),
        Capability::MissingNativeResource("build/Release/kugou_qrc_decode.node".into())
    );
    assert_eq!(
        host.decode(Format::KugouKrc { content_type: 0 }, KUGOU_KRC.trim())
            .unwrap()
            .original
            .len(),
        1
    );
}

#[test]
fn web_reports_native_only_formats_unavailable_and_keeps_playback_independent() {
    let web = WebDecoder;
    assert_eq!(
        web.decode(Format::KugouQrc, "encoded"),
        Err(DecodeError::Unavailable(Capability::UnsupportedOnWeb))
    );
    assert_eq!(
        web.decode(Format::Qrc, QQ_QRC.trim()).unwrap().original[0].words[0].text,
        "Hello"
    );

    let host = Host::web();
    assert_eq!(
        host.capability(Format::KugouQrc),
        Capability::UnsupportedOnWeb
    );
    assert_eq!(host.capability(Format::Qrc), Capability::Available);
    assert_eq!(
        host.decode(Format::KugouKrc { content_type: 0 }, KUGOU_KRC.trim())
            .unwrap()
            .original
            .len(),
        1
    );
}

#[test]
fn decoder_trait_provides_stable_consumer_contract() {
    let decoder: &dyn Decoder = &WebDecoder;
    assert_eq!(
        decoder
            .decode(Format::KugouKrc { content_type: 0 }, KUGOU_KRC.trim())
            .unwrap()
            .original
            .len(),
        1
    );
}
