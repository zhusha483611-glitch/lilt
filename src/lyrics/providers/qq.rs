//! QQ Music lyric and comment provider.
use crate::error::{AppError, AppResult};
use crate::lyrics::parse::{LyricsResult, parse_lrc, parse_qrc};
use crate::model::lyrics_comments::SongCommentPage;
use crate::model::song::{Song, SongPlatform};
use crate::music_api::qq::{self, QqLyricsPayload};

const QRC_KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";

pub fn decrypt_qrc(raw: &str) -> AppResult<String> {
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.is_empty() {
        return Ok(String::new());
    }
    if !hex.len().is_multiple_of(16) {
        return Err(AppError::Parse("Invalid QQ QRC ciphertext length".into()));
    }
    let bytes = hex
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|x| u8::from_str_radix(std::str::from_utf8(x).unwrap_or_default(), 16))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Parse(e.to_string()))?;
    inflate_zlib_with_padding(&triple_des_decrypt(&bytes))
}
fn looks_hex(s: &str) -> bool {
    let s = s.trim();
    s.len() >= 16 && s.len().is_multiple_of(2) && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn looks_lrc(s: &str) -> bool {
    let s = s.trim_start();
    s.starts_with('[')
        && s.get(1..)
            .is_some_and(|x| x.chars().take(8).any(|c| c == ':'))
}
fn decode(value: &str) -> String {
    if value.trim().is_empty() || !looks_hex(value) || looks_lrc(value) {
        value.into()
    } else {
        decrypt_qrc(value).unwrap_or_default()
    }
}
fn to_result(payload: QqLyricsPayload) -> Option<LyricsResult> {
    let lyric = decode(&payload.lyric);
    if lyric.is_empty() {
        return None;
    }
    let trans = decode(&payload.trans);
    let roma = decode(&payload.roma);
    let result = if lyric.contains("<Lyric_1")
        || lyric
            .lines()
            .any(|x| x.trim_start().starts_with('[') && x.contains(','))
    {
        parse_qrc(
            &lyric,
            (!trans.is_empty()).then_some(trans.as_str()),
            (!roma.is_empty()).then_some(roma.as_str()),
            &[],
        )
    } else {
        parse_lrc(
            Some(&lyric),
            (!trans.is_empty()).then_some(trans.as_str()),
            (!roma.is_empty()).then_some(roma.as_str()),
            &[],
        )?
    };
    (!result.original.is_empty()).then_some(result)
}
fn numeric_id(song: &Song) -> Option<String> {
    let id = song
        .lx
        .as_ref()
        .and_then(|x| x.song_id.as_deref())
        .or_else(|| {
            (matches!(song.platform, SongPlatform::Qq)
                && song.id.bytes().all(|b| b.is_ascii_digit()))
            .then_some(song.id.as_str())
        })?;
    let id = id.trim();
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id.into())
}
fn songmid(song: &Song) -> Option<String> {
    song.lx
        .as_ref()
        .and_then(|x| x.songmid.clone())
        .or_else(|| {
            (!song.id.is_empty() && !song.id.bytes().all(|b| b.is_ascii_digit()))
                .then_some(song.id.clone())
        })
}
async fn resolve(song: &Song) -> AppResult<(String, String, String, String, String, u64)> {
    let mut id = numeric_id(song);
    let mut mid = songmid(song);
    let mut title = song.name.clone();
    let mut album = song.album.clone();
    let mut artist = song.artist.clone();
    let mut duration = song.duration.max(0.0).round() as u64;
    if id.is_none()
        && let Some(m) = mid.as_deref()
        && let Some(d) = qq::song_detail(m).await?
    {
        id = Some(d.id);
        mid = Some(d.mid);
        if !d.title.is_empty() {
            title = d.title
        }
        if !d.album.is_empty() {
            album = d.album
        }
        if !d.artist.is_empty() {
            artist = d.artist
        }
        if d.duration > 0 {
            duration = d.duration
        }
    }
    if id.is_none() || mid.is_none() {
        let mut matches = qq::search(format!("{} {}", song.name, song.artist).trim(), 1, 5).await?;
        if let Some(x) = matches
            .drain(..)
            .find(|x| id.as_deref().is_none_or(|v| v == x.id))
        {
            id = Some(x.id);
            mid = Some(x.mid);
            if !x.title.is_empty() {
                title = x.title
            }
            if !x.album.is_empty() {
                album = x.album
            }
            if !x.artist.is_empty() {
                artist = x.artist
            }
            if x.duration > 0 {
                duration = x.duration / 1000
            }
        }
    }
    let id = id.ok_or_else(|| AppError::InvalidInput("QQ song ID is unavailable".into()))?;
    Ok((id, mid.unwrap_or_default(), title, album, artist, duration))
}
pub async fn fetch_lyrics(song: &Song) -> AppResult<Option<LyricsResult>> {
    let (id, mid, title, album, artist, duration) = resolve(song).await?;
    if let Some(p) = qq::lyric_payload(&id, &title, &album, &artist, duration).await?
        && let Some(x) = to_result(p)
    {
        return Ok(Some(x));
    }
    if mid.is_empty() {
        return Ok(None);
    }
    Ok(qq::legacy_lyric(&mid).await?.and_then(to_result))
}
pub async fn fetch_comments(song: &Song, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let (id, ..) = resolve(song).await?;
    qq::comments(&id, page, limit).await
}
pub async fn fetch_hot_comments(song: &Song, page: u64, limit: u64) -> AppResult<SongCommentPage> {
    let (id, ..) = resolve(song).await?;
    qq::hot_comments(&id, page, limit).await
}

// DES tables and QRC's ECB 3DES (D-E-D) decrypt.
const IP: [u8; 64] = [
    58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6,
    64, 56, 48, 40, 32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61,
    53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const FP: [u8; 64] = [
    40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30,
    37, 5, 45, 13, 53, 21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27,
    34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const E: [u8; 48] = [
    32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18,
    19, 20, 21, 20, 21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
];
const P: [u8; 32] = [
    16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19,
    13, 30, 6, 22, 11, 4, 25,
];
const PC1: [u8; 56] = [
    57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60,
    52, 44, 36, 63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29,
    21, 13, 5, 28, 20, 12, 4,
];
const PC2: [u8; 48] = [
    14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52,
    31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const SH: [u8; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const S: [[[u8; 16]; 4]; 8] = [
    [
        [14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7],
        [0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11, 9, 5, 3, 8],
        [4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0],
        [15, 12, 8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13],
    ],
    [
        [15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10],
        [3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1, 10, 6, 9, 11, 5],
        [0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15],
        [13, 8, 10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9],
    ],
    [
        [10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8],
        [13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12, 11, 15, 1],
        [13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7],
        [1, 10, 13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12],
    ],
    [
        [7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15],
        [13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1, 10, 14, 9],
        [10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4],
        [3, 15, 0, 6, 10, 1, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14],
    ],
    [
        [2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9],
        [14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10, 3, 9, 8, 6],
        [4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14],
        [11, 8, 12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3],
    ],
    [
        [12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11],
        [10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14, 0, 11, 3, 8],
        [9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6],
        [4, 3, 2, 12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13],
    ],
    [
        [4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1],
        [13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12, 2, 15, 8, 6],
        [1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2],
        [6, 11, 13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12],
    ],
    [
        [13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7],
        [1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11, 0, 14, 9, 2],
        [7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8],
        [2, 1, 14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11],
    ],
];
fn perm(v: u64, b: u8, t: &[u8]) -> u64 {
    t.iter().fold(0, |x, p| (x << 1) | ((v >> (b - *p)) & 1))
}
fn keys(k: &[u8], rev: bool) -> [u64; 16] {
    let v = k.iter().fold(0, |x, b| (x << 8) | u64::from(*b));
    let z = perm(v, 64, &PC1);
    let (mut c, mut d) = ((z >> 28) & 0x0fff_ffff, z & 0x0fff_ffff);
    let mut out = [0; 16];
    for (i, s) in SH.into_iter().enumerate() {
        c = ((c << s) | (c >> (28 - s))) & 0x0fff_ffff;
        d = ((d << s) | (d >> (28 - s))) & 0x0fff_ffff;
        out[i] = perm((c << 28) | d, 56, &PC2)
    }
    if rev {
        out.reverse()
    }
    out
}
fn des(x: &[u8], k: &[u8], rev: bool) -> [u8; 8] {
    let v = x.iter().fold(0, |x, b| (x << 8) | u64::from(*b));
    let z = perm(v, 64, &IP);
    let (mut l, mut r) = (z >> 32, z & 0xffff_ffff);
    for q in keys(k, rev) {
        let e = perm(r, 32, &E) ^ q;
        let mut sub = 0;
        for (i, sbox) in S.iter().enumerate() {
            let n = ((e >> (42 - i * 6)) & 63) as usize;
            let row = ((n & 32) >> 4) | (n & 1);
            sub = (sub << 4) | u64::from(sbox[row][(n >> 1) & 15])
        }
        let f = perm(sub, 32, &P);
        (l, r) = (r, l ^ f)
    }
    perm((r << 32) | l, 64, &FP).to_be_bytes()
}
fn triple_des_decrypt(data: &[u8]) -> Vec<u8> {
    data.as_chunks::<8>()
        .0
        .iter()
        .flat_map(|b| {
            let a = des(b, &QRC_KEY[16..], true);
            let c = des(&a, &QRC_KEY[8..16], false);
            des(&c, &QRC_KEY[..8], true)
        })
        .collect()
}

// Small RFC1951 inflater (fixed and dynamic Huffman blocks), avoiding a runtime dependency.
#[derive(Clone)]
struct Bits<'a> {
    d: &'a [u8],
    p: usize,
}
impl<'a> Bits<'a> {
    fn get(&mut self, n: usize) -> Option<u32> {
        if self.p + n > self.d.len() * 8 {
            return None;
        }
        let mut v = 0;
        for i in 0..n {
            v |= u32::from((self.d[(self.p + i) / 8] >> ((self.p + i) % 8)) & 1) << i
        }
        self.p += n;
        Some(v)
    }
}
#[derive(Clone)]
struct Huff {
    e: Vec<(u32, usize, u16)>,
}
fn huff(ls: &[u8]) -> Huff {
    let m = *ls.iter().max().unwrap_or(&0) as usize;
    let mut cnt = vec![0; m + 1];
    for &x in ls {
        if x > 0 {
            cnt[x as usize] += 1
        }
    }
    let mut next = vec![0; m + 1];
    let mut c = 0;
    for i in 1..=m {
        c = (c + cnt[i - 1]) << 1;
        next[i] = c
    }
    let mut e = vec![];
    for (s, &l) in ls.iter().enumerate() {
        if l > 0 {
            let x = next[l as usize];
            next[l as usize] += 1;
            e.push((x, l as usize, s as u16))
        }
    }
    Huff { e }
}
fn read_huff(r: &mut Bits<'_>, h: &Huff) -> Option<u16> {
    let mut c = 0;
    for n in 1..=15 {
        c = (c << 1) | r.get(1)?;
        if let Some(x) = h.e.iter().find(|(q, l, _)| *l == n && *q == c) {
            return Some(x.2);
        }
    }
    None
}
fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut r = Bits { d: data, p: 0 };
    let mut out = Vec::new();
    const LB: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LE: [usize; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 0,
    ];
    const DB: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DE: [usize; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    let fixed_lit = huff(
        &(0..288)
            .map(|i| {
                if i <= 143 {
                    8
                } else if i <= 255 {
                    9
                } else if i <= 279 {
                    7
                } else {
                    8
                }
            })
            .collect::<Vec<_>>(),
    );
    let fixed_dist = huff(&[5u8; 32]);
    loop {
        let last = r.get(1)? != 0;
        let kind = r.get(2)?;
        if kind == 0 {
            r.p = (r.p + 7) & !7;
            let len = r.get(16)? as usize;
            let nlen = r.get(16)? as usize;
            if len != (!nlen & 0xffff) {
                return None;
            }
            for _ in 0..len {
                out.push(r.get(8)? as u8);
            }
        } else if kind == 1 || kind == 2 {
            let (lit, dist) = if kind == 1 {
                (fixed_lit.clone(), fixed_dist.clone())
            } else {
                let nlit = r.get(5)? as usize + 257;
                let ndist = r.get(5)? as usize + 1;
                let ncode = r.get(4)? as usize + 4;
                let order = [
                    16usize, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut code_lengths = vec![0u8; 19];
                for index in 0..ncode {
                    code_lengths[order[index]] = r.get(3)? as u8;
                }
                let code_tree = huff(&code_lengths);
                let mut lengths = Vec::with_capacity(nlit + ndist);
                while lengths.len() < nlit + ndist {
                    let symbol = read_huff(&mut r, &code_tree)?;
                    match symbol {
                        0..=15 => lengths.push(symbol as u8),
                        16 => {
                            let repeat = r.get(2)? as usize + 3;
                            let value = *lengths.last()?;
                            if lengths.len() + repeat > nlit + ndist {
                                return None;
                            }
                            lengths.extend(std::iter::repeat_n(value, repeat));
                        }
                        17 => {
                            let repeat = r.get(3)? as usize + 3;
                            if lengths.len() + repeat > nlit + ndist {
                                return None;
                            }
                            lengths.extend(std::iter::repeat_n(0, repeat));
                        }
                        18 => {
                            let repeat = r.get(7)? as usize + 11;
                            if lengths.len() + repeat > nlit + ndist {
                                return None;
                            }
                            lengths.extend(std::iter::repeat_n(0, repeat));
                        }
                        _ => return None,
                    }
                }
                (huff(&lengths[..nlit]), huff(&lengths[nlit..]))
            };
            loop {
                let symbol = read_huff(&mut r, &lit)? as usize;
                if symbol < 256 {
                    out.push(symbol as u8);
                    continue;
                }
                if symbol == 256 {
                    break;
                }
                if !(257..=285).contains(&symbol) {
                    return None;
                }
                let index = symbol - 257;
                let length = LB[index] + r.get(LE[index])? as usize;
                let distance_symbol = read_huff(&mut r, &dist)? as usize;
                if distance_symbol >= DB.len() {
                    return None;
                }
                let distance = DB[distance_symbol] + r.get(DE[distance_symbol])? as usize;
                if distance == 0 || distance > out.len() {
                    return None;
                }
                for _ in 0..length {
                    let value = out[out.len() - distance];
                    out.push(value);
                }
            }
        } else {
            return None;
        }
        if last {
            return Some(out);
        }
    }
}

fn inflate_zlib_with_padding(data: &[u8]) -> AppResult<String> {
    if data.len() < 6 {
        return Err(AppError::Parse("QQ QRC inflate failed".into()));
    }
    for trim in 0..=7 {
        if data.len() <= trim {
            break;
        }
        let d = &data[..data.len() - trim];
        if d[0] & 15 == 8
            && let Some(x) = inflate(&d[2..d.len() - 4])
        {
            return String::from_utf8(x).map_err(|e| AppError::Parse(e.to_string()));
        }
    }
    Err(AppError::Parse("QQ QRC inflate failed".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_qrc() {
        let x = to_result(QqLyricsPayload {
            lyric: "[100,500]Hello(100,200)world(300,200)".into(),
            trans: "[00:00.10]世界".into(),
            roma: String::new(),
        })
        .unwrap();
        assert_eq!(x.original[0].words[0].text, "Hello");
        assert_eq!(x.translated.unwrap()[0].words[0].text, "世界")
    }
    #[test]
    fn lrc() {
        let x = to_result(QqLyricsPayload {
            lyric: "[00:01.00]hello".into(),
            trans: String::new(),
            roma: String::new(),
        })
        .unwrap();
        assert_eq!(x.original[0].start, 1000)
    }
    #[test]
    fn decrypts_qrc_fixture() {
        let decoded = decrypt_qrc(
            "008ff8bd4e8c885924cfe7ffd2e8710a3aa25920cf36f968b5dec419a88bbca93db3e884f772dd44",
        )
        .unwrap();
        assert_eq!(decoded, "[100,500]Hello(100,200)world(300,200)");
    }

    #[test]
    fn malformed() {
        assert!(decrypt_qrc("abc").is_err())
    }
}
