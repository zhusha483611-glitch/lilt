use serde::{Deserialize, Serialize};

pub use crate::model::song::SongPlatform;

impl SongPlatform {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Kuwo => "kuwo",
            Self::Qq => "qq",
            Self::Kugou => "kugou",
            Self::Migu => "migu",
            Self::Local => "local",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongIdentityInput {
    pub id: String,
    pub platform: SongPlatform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

pub fn get_song_identity_key(song: Option<&SongIdentityInput>) -> Option<String> {
    let song = song?;

    if matches!(&song.platform, SongPlatform::Local)
        && let Some(local_path) = song.local_path.as_deref().filter(|path| !path.is_empty())
    {
        return Some(format!("local:{local_path}"));
    }

    if song.id.is_empty() {
        return None;
    }

    Some(format!("{}:{}", song.platform.as_str(), song.id))
}

pub fn is_same_playable_song(
    left: Option<&SongIdentityInput>,
    right: Option<&SongIdentityInput>,
) -> bool {
    let left_key = get_song_identity_key(left);
    let right_key = get_song_identity_key(right);

    matches!((left_key, right_key), (Some(left), Some(right)) if left == right)
}
