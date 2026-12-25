use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

const URI_COMPONENT_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'$')
    .add(b'%')
    .add(b'&')
    .add(b'+')
    .add(b',')
    .add(b'/')
    .add(b':')
    .add(b';')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

pub fn get_online_playlist_browse_path(id: &str) -> String {
    format!(
        "/my-online-playlist/{}",
        utf8_percent_encode(id, URI_COMPONENT_ENCODE_SET)
    )
}

pub fn resolve_playlist_source_label(
    playlist_id: Option<&str>,
    playlist_name: Option<&str>,
) -> Option<String> {
    if let Some(name) = playlist_name.map(str::trim).filter(|name| !name.is_empty()) {
        return Some(name.to_owned());
    }

    let id = playlist_id?;

    let builtin = match id {
        "favorites" => Some("我喜欢的音乐"),
        "local-favorites" => Some("本地收藏"),
        "daily-recommend" => Some("每日推荐"),
        "recent" => Some("最近播放"),
        "local-library" => Some("本地音乐"),
        "personal-fm" => Some("私人 FM"),
        "netease-new-songs" => Some("新歌速递"),
        "netease-search" => Some("搜索结果"),
        "queue" => Some("播放队列"),
        _ => None,
    };
    if builtin.is_some() {
        return builtin.map(str::to_owned);
    }

    let label = if id.starts_with("search-") {
        "搜索结果"
    } else if id.starts_with("netease-intelligence-") {
        "心动模式"
    } else if id.starts_with("netease-playlist-") {
        "网易云歌单"
    } else if id.starts_with("online-playlist-") || id.starts_with("my-online-playlist-") {
        "在线歌单"
    } else if id.starts_with("online-album-") || id.starts_with("album-") {
        "专辑"
    } else if id.starts_with("artist-") {
        "歌手"
    } else if id.starts_with("toplist-") {
        "排行榜"
    } else if id.starts_with("local-album-") {
        "本地专辑"
    } else if id.starts_with("local-artist-") {
        "本地歌手"
    } else if id.starts_with("local_playlist_") {
        "本地歌单"
    } else {
        return None;
    };

    Some(label.to_owned())
}
