use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Netease,
    Kuwo,
    Qq,
    Kugou,
    Migu,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SongPlatform {
    Netease,
    Kuwo,
    Qq,
    Kugou,
    Migu,
    Local,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AudioQuality {
    #[serde(rename = "128k")]
    K128,
    #[serde(rename = "320k")]
    K320,
    #[serde(rename = "flac")]
    Flac,
    #[serde(rename = "flac24bit")]
    Flac24Bit,
    #[serde(rename = "hires")]
    Hires,
    #[serde(rename = "atmos")]
    Atmos,
    #[serde(rename = "master")]
    Master,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongReplayGain {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_gain_db: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_peak: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_gain_db: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_peak: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxSongQualityMeta {
    #[serde(rename = "type")]
    pub quality: AudioQuality,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxSongMeta {
    pub source: LxSourcePlatform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub songmid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub song_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_mid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub str_media_mid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copyright_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lrc_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mrc_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trc_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub img: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<LxSongQualityMeta>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "_types")]
    pub quality_details: Option<std::collections::BTreeMap<String, LxQualityDetails>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LxQualityDetails {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LxSourcePlatform {
    Wy,
    Tx,
    Kw,
    Kg,
    Mg,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub platform: Platform,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub id: String,
    pub name: String,
    pub artist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<Artist>>,
    pub album: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    pub duration: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lrc: Option<String>,
    pub platform: SongPlatform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<AudioQuality>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lx: Option<LxSongMeta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_file_size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_modified_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_track_no: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_disc_no: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_gain: Option<SongReplayGain>,
}
