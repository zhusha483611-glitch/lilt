//! Source-switch popover state and user choice persistence.
//!
//! Mirrors `SourceSwitchPopover.tsx` and `toggleSourceRegistry`: after a
//! fallback to another source the UI offers the alternative candidates and a
//! "reject auto-switch" action; the user's choice becomes a sticky source for
//! the origin song or clears the automatic fallback for this session.

use crate::model::song::Song;
use crate::playback::runtime::{SourceCandidate, song_identity_key};

#[derive(Clone, Debug, PartialEq)]
pub struct SourceSwitchAlternative {
    pub platform: crate::model::song::SongPlatform,
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
}

impl From<&Song> for SourceSwitchAlternative {
    fn from(song: &Song) -> Self {
        Self {
            platform: song.platform.clone(),
            id: song.id.clone(),
            name: song.name.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            duration: song.duration,
        }
    }
}

/// Structured badge payload for a temporary cross-source fallback.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceSwitchInfo {
    pub from_platform: crate::model::song::SongPlatform,
    pub to_platform: crate::model::song::SongPlatform,
    pub to_song_id: String,
    pub to_song_name: String,
    pub to_song_artist: String,
    pub to_song_album: Option<String>,
}

impl SourceSwitchInfo {
    pub fn between(origin: &Song, replacement: &Song) -> Self {
        Self {
            from_platform: origin.platform.clone(),
            to_platform: replacement.platform.clone(),
            to_song_id: replacement.id.clone(),
            to_song_name: replacement.name.clone(),
            to_song_artist: replacement.artist.clone(),
            to_song_album: (!replacement.album.is_empty()).then(|| replacement.album.clone()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceSwitchPopoverState {
    pub open: bool,
    pub origin_song: Option<Song>,
    pub current_source: Option<SourceCandidate>,
    pub alternatives: Vec<SourceSwitchAlternative>,
    pub info: Option<SourceSwitchInfo>,
}

/// Action selected in the popover.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceSwitchChoice {
    /// Switch to one of the listed alternatives.
    Pick(SourceSwitchAlternative),
    /// Reject automatic fallback for this song and try the origin again.
    RejectAutoSwitch,
    /// Close the popover without changing anything.
    Dismiss,
}

/// Result of applying a user choice.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceSwitchResolution {
    /// Remember this candidate as sticky for the origin song and play it.
    UseSticky(Box<SourceCandidate>),
    /// Clear the sticky choice and reject the current fallback.
    ClearSticky {
        origin_song: Box<Song>,
        rejected: Box<SourceCandidate>,
    },
    /// No state change.
    Dismissed,
}

impl SourceSwitchPopoverState {
    /// Open the popover for a completed fallback.
    pub fn show(
        &mut self,
        origin_song: Song,
        current_source: SourceCandidate,
        info: SourceSwitchInfo,
        alternatives: Vec<SourceSwitchAlternative>,
    ) {
        self.open = true;
        self.origin_song = Some(origin_song);
        self.current_source = Some(current_source);
        self.info = Some(info);
        self.alternatives = alternatives;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn apply_choice(&mut self, choice: SourceSwitchChoice) -> SourceSwitchResolution {
        let resolution = match choice {
            SourceSwitchChoice::Pick(alternative) => {
                let origin = self.origin_song.clone();
                match origin {
                    Some(origin) => {
                        let candidate = SourceCandidate::FindMusic {
                            song: song_from_alternative(&alternative),
                        };
                        self.current_source = Some(candidate.clone());
                        self.info = Some(SourceSwitchInfo {
                            from_platform: origin.platform.clone(),
                            to_platform: alternative.platform.clone(),
                            to_song_id: alternative.id.clone(),
                            to_song_name: alternative.name.clone(),
                            to_song_artist: alternative.artist.clone(),
                            to_song_album: (!alternative.album.is_empty())
                                .then(|| alternative.album.clone()),
                        });
                        SourceSwitchResolution::UseSticky(Box::new(candidate))
                    }
                    None => SourceSwitchResolution::Dismissed,
                }
            }
            SourceSwitchChoice::RejectAutoSwitch => {
                match (self.origin_song.clone(), self.current_source.clone()) {
                    (Some(origin), Some(rejected)) => SourceSwitchResolution::ClearSticky {
                        origin_song: Box::new(origin),
                        rejected: Box::new(rejected),
                    },
                    _ => SourceSwitchResolution::Dismissed,
                }
            }
            SourceSwitchChoice::Dismiss => SourceSwitchResolution::Dismissed,
        };
        self.close();
        resolution
    }

    /// The sticky registry key for the origin song, when one is open.
    pub fn origin_key(&self) -> Option<String> {
        self.origin_song.as_ref().map(song_identity_key)
    }
}

fn song_from_alternative(alternative: &SourceSwitchAlternative) -> Song {
    Song {
        id: alternative.id.clone(),
        name: alternative.name.clone(),
        artist: alternative.artist.clone(),
        artists: None,
        album: alternative.album.clone(),
        album_id: None,
        duration: alternative.duration,
        cover: None,
        url: None,
        lrc: None,
        platform: alternative.platform.clone(),
        quality: None,
        lx: None,
        local_path: None,
        local_folder: None,
        local_file_size: None,
        local_modified_at: None,
        local_track_no: None,
        local_disc_no: None,
        replay_gain: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::song::SongPlatform;

    fn song(id: &str, platform: SongPlatform) -> Song {
        Song {
            id: id.to_owned(),
            name: format!("name-{id}"),
            artist: "artist".to_owned(),
            artists: None,
            album: "album".to_owned(),
            album_id: None,
            duration: 100.0,
            cover: None,
            url: None,
            lrc: None,
            platform,
            quality: None,
            lx: None,
            local_path: None,
            local_folder: None,
            local_file_size: None,
            local_modified_at: None,
            local_track_no: None,
            local_disc_no: None,
            replay_gain: None,
        }
    }

    #[test]
    fn show_and_pick_alternative_produces_sticky_candidate() {
        let origin = song("o", SongPlatform::Netease);
        let replacement = song("r", SongPlatform::Qq);
        let candidate = SourceCandidate::FindMusic {
            song: replacement.clone(),
        };
        let alternative = SourceSwitchAlternative::from(&replacement);
        let mut state = SourceSwitchPopoverState::default();
        state.show(
            origin.clone(),
            candidate,
            SourceSwitchInfo::between(&origin, &replacement),
            vec![
                alternative.clone(),
                SourceSwitchAlternative::from(&song("k", SongPlatform::Kuwo)),
            ],
        );
        assert!(state.open);
        assert_eq!(state.alternatives.len(), 2);
        assert!(state.origin_key().is_some());
        let resolution = state.apply_choice(SourceSwitchChoice::Pick(alternative));
        assert!(!state.open);
        match resolution {
            SourceSwitchResolution::UseSticky(candidate) => {
                assert_eq!(candidate.song().id, "r");
                assert_eq!(candidate.key(), "findMusic:qq:r");
            }
            other => panic!("unexpected {other:?}"),
        }
        let info = state.info.unwrap();
        assert_eq!(info.from_platform, SongPlatform::Netease);
        assert_eq!(info.to_platform, SongPlatform::Qq);
    }

    #[test]
    fn reject_auto_switch_returns_origin_and_rejected_candidate() {
        let origin = song("o", SongPlatform::Netease);
        let replacement = song("r", SongPlatform::Qq);
        let candidate = SourceCandidate::FindMusic { song: replacement };
        let mut state = SourceSwitchPopoverState::default();
        state.show(
            origin.clone(),
            candidate.clone(),
            SourceSwitchInfo::between(&origin, &song("r", SongPlatform::Qq)),
            Vec::new(),
        );
        let resolution = state.apply_choice(SourceSwitchChoice::RejectAutoSwitch);
        assert_eq!(
            resolution,
            SourceSwitchResolution::ClearSticky {
                origin_song: Box::new(origin),
                rejected: Box::new(candidate)
            }
        );
        assert!(!state.open);
    }

    #[test]
    fn dismiss_and_missing_origin_are_noops() {
        let mut state = SourceSwitchPopoverState::default();
        assert_eq!(
            state.apply_choice(SourceSwitchChoice::Pick(SourceSwitchAlternative {
                platform: SongPlatform::Qq,
                id: "x".to_owned(),
                name: "x".to_owned(),
                artist: "a".to_owned(),
                album: "b".to_owned(),
                duration: 1.0,
            })),
            SourceSwitchResolution::Dismissed
        );
        assert_eq!(
            state.apply_choice(SourceSwitchChoice::RejectAutoSwitch),
            SourceSwitchResolution::Dismissed
        );
        state.show(
            song("o", SongPlatform::Netease),
            SourceCandidate::Origin {
                song: song("o", SongPlatform::Netease),
            },
            SourceSwitchInfo::between(
                &song("o", SongPlatform::Netease),
                &song("o", SongPlatform::Netease),
            ),
            Vec::new(),
        );
        assert_eq!(
            state.apply_choice(SourceSwitchChoice::Dismiss),
            SourceSwitchResolution::Dismissed
        );
        assert!(!state.open);
    }
}
