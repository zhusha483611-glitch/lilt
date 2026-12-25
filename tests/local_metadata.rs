use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lilt::local_music::metadata::{read_local_song_metadata, write_local_song_tags};
use lilt::model::local_metadata::LocalSongEmbeddedTags;
use lofty::TextEncoding;
use lofty::ape::{ApeItem, ApeTag};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::id3::v2::{Frame, Id3v2Tag, UnsynchronizedTextFrame};
use lofty::id3::v2::{FrameId, SynchronizedTextFrame, TimestampFormat};
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag, TagItem, TagType};

static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let unique = format!(
            "{}-{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock is after the Unix epoch")
                .as_nanos(),
            std::process::id(),
            NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(format!("sollin-local-metadata-{unique}"));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn wav(&self) -> PathBuf {
        let path = self.0.join("track.wav");
        write_silent_wav(&path);
        path
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove test directory");
    }
}

fn write_silent_wav(path: &Path) {
    let sample_rate = 8_000_u32;
    let sample_count = sample_rate / 2;
    let data_size = sample_count * 2;
    let mut bytes = Vec::with_capacity(44 + data_size as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    bytes.resize(44 + data_size as usize, 0);
    fs::write(path, bytes).expect("write WAV fixture");
}

fn write_minimal_mp3(path: &Path) {
    // MPEG-1 Layer III, 128 kbps, 44.1 kHz frames (417 bytes each).
    let mut bytes = Vec::new();
    for _ in 0..10 {
        bytes.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
        bytes.resize(bytes.len() + 413, 0);
    }
    fs::write(path, bytes).expect("write MP3 fixture");
}

#[test]
fn writes_and_reads_standard_local_audio_tags_from_a_real_wav_file() {
    let directory = TestDirectory::new();
    let file_path = directory.wav();
    let tags = LocalSongEmbeddedTags {
        title: Some("Song title".to_owned()),
        artist: Some("Artist".to_owned()),
        album: Some("Album".to_owned()),
        album_artist: Some("Album artist".to_owned()),
        composers: Some(vec!["Composer".to_owned()]),
        genres: Some(vec!["Ambient".to_owned()]),
        year: Some(2024),
        track_no: Some(2),
        track_total: Some(9),
        disc_no: Some(1),
        disc_total: Some(2),
        comment: Some("A comment".to_owned()),
        lyrics: Some("[00:01.00]A lyric".to_owned()),
        tlyric: Some("[00:01.00]Translation".to_owned()),
        rlyric: Some("[00:01.00]Romanization".to_owned()),
        lxlyric: Some("[00:01.00]Word lyric".to_owned()),
    };

    write_local_song_tags(&file_path, &tags).expect("write audio tags");
    let detail = read_local_song_metadata(&file_path, None, false, true).expect("read metadata");

    assert_eq!(detail.tags.title.as_deref(), Some("Song title"));
    assert_eq!(detail.tags.artist.as_deref(), Some("Artist"));
    assert_eq!(detail.tags.album.as_deref(), Some("Album"));
    assert_eq!(detail.tags.album_artist.as_deref(), Some("Album artist"));
    assert_eq!(
        detail.tags.composers.as_deref(),
        Some(["Composer".to_owned()].as_slice())
    );
    assert_eq!(
        detail.tags.genres.as_deref(),
        Some(["Ambient".to_owned()].as_slice())
    );
    assert_eq!(detail.tags.year, Some(2024));
    assert_eq!(detail.tags.track_no, Some(2));
    assert_eq!(detail.tags.track_total, Some(9));
    assert_eq!(detail.tags.disc_no, Some(1));
    assert_eq!(detail.tags.disc_total, Some(2));
    assert_eq!(detail.tags.comment.as_deref(), Some("A comment"));
    assert_eq!(detail.tags.lyrics.as_deref(), Some("[00:01.00]A lyric"));
    assert_eq!(detail.tags.tlyric.as_deref(), Some("[00:01.00]Translation"));
    assert_eq!(
        detail.tags.rlyric.as_deref(),
        Some("[00:01.00]Romanization")
    );
    assert_eq!(detail.tags.lxlyric.as_deref(), Some("[00:01.00]Word lyric"));
    assert_eq!(detail.song.name, "Song title");
    assert_eq!(detail.song.platform, lilt::model::song::SongPlatform::Local);
    assert_eq!(detail.sample_rate, Some(8_000));
    assert_eq!(detail.codec.as_deref(), Some("PCM"));
}

#[test]
fn resolves_an_external_cover_alongside_external_lyrics() {
    let directory = TestDirectory::new();
    let file_path = directory.wav();
    let cover_path = directory.0.join("track.jpg");
    fs::write(&cover_path, b"jpeg fixture").expect("write external cover fixture");
    fs::write(
        file_path.with_extension("lrc"),
        "[00:01.00]external lyric\n",
    )
    .expect("write external lyric fixture");

    let detail = read_local_song_metadata(&file_path, None, true, false)
        .expect("read metadata with external fallbacks");

    assert!(
        detail
            .cover
            .as_deref()
            .is_some_and(|cover| cover.ends_with("track.jpg"))
    );
    assert_eq!(detail.song.lrc.as_deref(), Some("[00:01.00]external lyric"));
}

#[test]
fn falls_back_to_all_track_artists_before_album_artist() {
    let directory = TestDirectory::new();
    let file_path = directory.wav();
    write_local_song_tags(
        &file_path,
        &LocalSongEmbeddedTags {
            title: Some("Song title".to_owned()),
            album_artist: Some("Album artist".to_owned()),
            ..LocalSongEmbeddedTags::default()
        },
    )
    .expect("write embedded audio metadata");

    let mut tagged_file = Probe::open(&file_path)
        .expect("open WAV fixture")
        .read()
        .expect("read WAV fixture");
    let mut tag = tagged_file.tag(TagType::Id3v2).expect("ID3 tag").clone();
    tag.remove_key(ItemKey::TrackArtist);
    tag.push(TagItem::new(
        ItemKey::TrackArtists,
        ItemValue::Text("Artist A".to_owned()),
    ));
    tag.push(TagItem::new(
        ItemKey::TrackArtists,
        ItemValue::Text("Artist B".to_owned()),
    ));
    tagged_file.remove(TagType::Id3v2);
    tagged_file.insert_tag(tag);
    tagged_file
        .save_to_path(&file_path, lofty::config::WriteOptions::default())
        .expect("save multi-artist metadata");

    let detail = read_local_song_metadata(&file_path, None, false, true).expect("read metadata");

    assert_eq!(detail.tags.artist.as_deref(), Some("Artist A & Artist B"));
    assert_eq!(detail.song.artist, "Artist A & Artist B");
}

#[test]
fn rejects_blank_paths_at_the_metadata_boundary() {
    assert!(read_local_song_metadata(Path::new("  "), None, false, false).is_err());
}

#[test]
fn external_lyrics_follow_the_requested_priority_and_skip_option() {
    let directory = TestDirectory::new();
    let file_path = directory.wav();
    write_local_song_tags(
        &file_path,
        &LocalSongEmbeddedTags {
            lyrics: Some("embedded".to_owned()),
            ..LocalSongEmbeddedTags::default()
        },
    )
    .expect("write embedded lyrics");
    fs::write(file_path.with_extension("lrc"), "external\n").expect("write external LRC");

    let embedded_first = read_local_song_metadata(&file_path, None, false, false)
        .expect("read embedded-first metadata");
    let external_first = read_local_song_metadata(&file_path, None, true, false)
        .expect("read external-first metadata");
    let skip_external = read_local_song_metadata(&file_path, None, true, true)
        .expect("read metadata while skipping external lyrics");

    assert_eq!(embedded_first.song.lrc.as_deref(), Some("embedded"));
    assert_eq!(external_first.song.lrc.as_deref(), Some("external"));
    assert_eq!(skip_external.song.lrc.as_deref(), Some("embedded"));
}

#[test]
fn reads_legacy_id3_lyrics_with_a_nonempty_descriptor() {
    let directory = TestDirectory::new();
    let file_path = directory.wav();
    let mut tagged_file = Probe::open(&file_path)
        .expect("open WAV fixture")
        .read()
        .expect("read WAV fixture");
    let mut id3 = Id3v2Tag::new();
    id3.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
        TextEncoding::UTF8,
        *b"eng",
        "Lyrics".to_owned(),
        "legacy embedded lyric".to_owned(),
    )));
    tagged_file.insert_tag(Tag::from(id3));
    tagged_file
        .save_to_path(&file_path, lofty::config::WriteOptions::default())
        .expect("save legacy ID3 lyrics");

    let detail =
        read_local_song_metadata(&file_path, None, false, true).expect("read legacy lyrics");

    assert_eq!(detail.tags.lyrics.as_deref(), Some("legacy embedded lyric"));
    assert_eq!(detail.song.lrc.as_deref(), Some("legacy embedded lyric"));
}

#[test]
fn reads_ape_custom_lyric_fields_from_a_real_mp3_file() {
    let directory = TestDirectory::new();
    let file_path = directory.0.join("track.mp3");
    write_minimal_mp3(&file_path);
    let mut tagged_file = Probe::open(&file_path)
        .expect("open MP3 fixture")
        .read()
        .expect("read MP3 fixture");
    let mut ape = ApeTag::new();
    for (key, value) in [
        ("LYRICS", "main lyric"),
        ("LYRICS_TRANSLATION", "translated"),
        ("LYRICS_ROMANIZED", "romanized"),
        ("LYRICS_WORD_TIMED", "word-timed"),
    ] {
        ape.insert(
            ApeItem::new(key.to_owned(), ItemValue::Text(value.to_owned())).expect("APE item"),
        );
    }
    tagged_file.insert_tag(Tag::from(ape));
    tagged_file
        .save_to_path(&file_path, lofty::config::WriteOptions::default())
        .expect("save APE lyrics");

    let detail = read_local_song_metadata(&file_path, None, false, true).expect("read APE lyrics");

    assert_eq!(detail.tags.lyrics.as_deref(), Some("main lyric"));
    assert_eq!(detail.tags.tlyric.as_deref(), Some("translated"));
    assert_eq!(detail.tags.rlyric.as_deref(), Some("romanized"));
    assert_eq!(detail.tags.lxlyric.as_deref(), Some("word-timed"));
    assert_eq!(detail.codec.as_deref(), Some("MPEG 1 Layer 3"));
}

#[test]
fn writes_word_timed_lyrics_as_absolute_millisecond_sylt_and_keeps_raw_text() {
    let directory = TestDirectory::new();
    let file_path = directory.0.join("track.mp3");
    write_minimal_mp3(&file_path);
    let raw_lyrics = "[00:01.000]<0,100>hello<125,100>world<bad,offset>ignored";

    write_local_song_tags(
        &file_path,
        &LocalSongEmbeddedTags {
            lyrics: Some("plain lyric".to_owned()),
            lxlyric: Some(raw_lyrics.to_owned()),
            ..LocalSongEmbeddedTags::default()
        },
    )
    .expect("write timed lyrics");

    let mut tagged_file = Probe::open(&file_path)
        .expect("open MP3 fixture")
        .read()
        .expect("read MP3 fixture");
    let id3 = Id3v2Tag::from(tagged_file.tag(TagType::Id3v2).expect("ID3 tag").clone());
    let sylt = id3.into_iter().find_map(|frame| match frame {
        Frame::Binary(binary) if binary.id() == &FrameId::Valid("SYLT".into()) => {
            SynchronizedTextFrame::parse(
                &binary.data,
                lofty::config::ParsingMode::BestAttempt,
                binary.flags(),
            )
            .ok()
        }
        _ => None,
    });
    let sylt = sylt.expect("absolute-millisecond SYLT frame");

    assert_eq!(sylt.timestamp_format, TimestampFormat::MS);
    assert_eq!(
        sylt.content,
        [(1_000, "hello".to_owned()), (1_125, "world".to_owned())]
    );
    let detail = read_local_song_metadata(&file_path, None, false, true).expect("read metadata");
    assert_eq!(detail.tags.lyrics.as_deref(), Some("plain lyric"));
    assert_eq!(detail.tags.lxlyric.as_deref(), Some(raw_lyrics));

    let mut id3 = Id3v2Tag::from(tagged_file.tag(TagType::Id3v2).expect("ID3 tag").clone());
    id3.remove_user_text("LYRICS_WORD_TIMED");
    tagged_file.remove(TagType::Id3v2);
    tagged_file.insert_tag(Tag::from(id3));
    tagged_file
        .save_to_path(&file_path, lofty::config::WriteOptions::default())
        .expect("save SYLT without raw lyric field");
    let sylt_fallback = read_local_song_metadata(&file_path, None, false, true)
        .expect("read SYLT-only word-timed lyrics");
    assert_eq!(
        sylt_fallback.tags.lxlyric.as_deref(),
        Some("[00:01.000]hello\n[00:01.125]world")
    );
}
