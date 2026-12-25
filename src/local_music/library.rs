use crate::model::song::{Song, SongPlatform};

pub fn normalize_folders(folders: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();

    for folder in folders {
        let folder = folder.trim();
        if folder.is_empty() || normalized.iter().any(|existing| existing == folder) {
            continue;
        }

        normalized.push(folder.to_owned());
    }

    normalized
}

pub fn replace_local_song(songs: &[Song], song: &Song) -> Option<Vec<Song>> {
    if song.platform != SongPlatform::Local {
        return None;
    }

    let local_path = song.local_path.as_deref().filter(|path| !path.is_empty())?;
    let mut changed = false;
    let replaced = songs
        .iter()
        .map(|existing| {
            if existing.platform != SongPlatform::Local
                || existing.local_path.as_deref() != Some(local_path)
            {
                return existing.clone();
            }

            changed = true;
            let mut updated = song.clone();
            if existing.url.as_deref().is_some_and(|url| !url.is_empty()) {
                updated.url.clone_from(&existing.url);
            }
            if updated.artists.is_none() {
                updated.artists.clone_from(&existing.artists);
            }
            if updated.album_id.is_none() {
                updated.album_id.clone_from(&existing.album_id);
            }
            if updated.cover.is_none() {
                updated.cover.clone_from(&existing.cover);
            }
            if updated.lrc.is_none() {
                updated.lrc.clone_from(&existing.lrc);
            }
            if updated.quality.is_none() {
                updated.quality.clone_from(&existing.quality);
            }
            if updated.lx.is_none() {
                updated.lx.clone_from(&existing.lx);
            }
            if updated.local_folder.is_none() {
                updated.local_folder.clone_from(&existing.local_folder);
            }
            if updated.local_file_size.is_none() {
                updated
                    .local_file_size
                    .clone_from(&existing.local_file_size);
            }
            if updated.local_modified_at.is_none() {
                updated
                    .local_modified_at
                    .clone_from(&existing.local_modified_at);
            }
            if updated.local_track_no.is_none() {
                updated.local_track_no.clone_from(&existing.local_track_no);
            }
            if updated.local_disc_no.is_none() {
                updated.local_disc_no.clone_from(&existing.local_disc_no);
            }
            if updated.replay_gain.is_none() {
                updated.replay_gain.clone_from(&existing.replay_gain);
            }
            updated
        })
        .collect();

    changed.then_some(replaced)
}
