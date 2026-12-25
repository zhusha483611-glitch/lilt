use lilt::model::player::{AudioEffectsState, LyricsPlayerMode, PlayMode, PlayerState};

#[test]
fn player_state_round_trips_existing_json_shape() {
    let stored = serde_json::json!({
        "currentSong": null,
        "playlist": [],
        "playlistId": "daily",
        "playlistName": "Daily",
        "isPlaying": false,
        "currentTime": 0.0,
        "duration": 0.0,
        "volume": 0.8,
        "isMuted": false,
        "playMode": "shuffle",
        "isLoading": false
    });

    let player: PlayerState = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(serde_json::to_value(player).unwrap(), stored);
}

#[test]
fn effects_keep_numeric_eq_keys_and_external_enum_literals() {
    let effects: AudioEffectsState = serde_json::from_value(serde_json::json!({
        "audioVisualizationEnabled": true,
        "eqEnabled": true,
        "eqPresetId": "custom",
        "eqGains": {"60": 2.5, "1000": -1.0},
        "reverbEnabled": false,
        "reverbPresetId": "room",
        "reverbMainGain": 0.8,
        "reverbSendGain": 0.2,
        "spatialAudioEnabled": true,
        "spatialAudioRadius": 10.0,
        "spatialAudioSpeed": 1.0,
        "playbackRate": 1.0,
        "loudnessEqEnabled": false,
        "loudnessTargetDb": -14.0
    }))
    .unwrap();

    let encoded = serde_json::to_value(effects).unwrap();
    assert_eq!(encoded["eqGains"]["60"], 2.5);
    assert_eq!(serde_json::to_value(PlayMode::Single).unwrap(), "single");
    assert_eq!(
        serde_json::to_value(LyricsPlayerMode::Mineradio).unwrap(),
        "mineradio"
    );
}
