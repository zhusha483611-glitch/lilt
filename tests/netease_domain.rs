use lilt::error::AppError;
use lilt::netease::auth::{NeteaseAuth, NeteasePlaylistGroups, NeteasePlaylistInfo};
use lilt::netease::domain::{AUTH_REQUIRED_MESSAGE, NeteaseDomain};
use lilt::netease::domain_dto::{
    NeteaseCreatedPlaylist, NeteaseLikeRequest, NeteaseMvPlayback, NeteasePlaylistEditRequest,
    NeteasePlaylistPage, NeteasePlaylistTrackEditRequest, NeteasePlaylistTrackOperation,
};

#[test]
fn domain_dtos_match_netease_page_fixtures() {
    let edit: NeteasePlaylistEditRequest =
        serde_json::from_str(include_str!("fixtures/netease_domain/playlist_edit.json")).unwrap();
    assert_eq!(edit.id, 7);
    assert_eq!(edit.name, "晚间混音");
    assert_eq!(edit.tags.as_deref(), Some("pop|night"));
    assert_eq!(
        serde_json::to_value(&edit).unwrap(),
        serde_json::from_str::<serde_json::Value>(include_str!(
            "fixtures/netease_domain/playlist_edit.json"
        ))
        .unwrap()
    );

    let tracks: NeteasePlaylistTrackEditRequest = serde_json::from_str(include_str!(
        "fixtures/netease_domain/playlist_tracks_delete.json"
    ))
    .unwrap();
    assert_eq!(tracks.operation, NeteasePlaylistTrackOperation::Delete);
    assert_eq!(tracks.track_ids, vec![101, 102]);
    assert_eq!(
        serde_json::to_value(&tracks).unwrap(),
        serde_json::from_str::<serde_json::Value>(include_str!(
            "fixtures/netease_domain/playlist_tracks_delete.json"
        ))
        .unwrap()
    );

    let added_tracks: NeteasePlaylistTrackEditRequest = serde_json::from_str(include_str!(
        "fixtures/netease_domain/playlist_tracks_add.json"
    ))
    .unwrap();
    assert_eq!(added_tracks.operation, NeteasePlaylistTrackOperation::Add);
    assert_eq!(added_tracks.playlist_id, 7);
    assert_eq!(
        serde_json::to_value(&added_tracks).unwrap(),
        serde_json::from_str::<serde_json::Value>(include_str!(
            "fixtures/netease_domain/playlist_tracks_add.json"
        ))
        .unwrap()
    );

    let playback: NeteaseMvPlayback =
        serde_json::from_str(include_str!("fixtures/netease_domain/mv_playback.json")).unwrap();
    assert_eq!(playback.resolution, 720);
    assert_eq!(
        serde_json::to_value(&playback).unwrap(),
        serde_json::from_str::<serde_json::Value>(include_str!(
            "fixtures/netease_domain/mv_playback.json"
        ))
        .unwrap()
    );

    let created: NeteaseCreatedPlaylist = serde_json::from_str(include_str!(
        "fixtures/netease_domain/created_playlist.json"
    ))
    .unwrap();
    assert_eq!(created.id, 19);
    assert_eq!(created.name, "新建歌单");
    assert_eq!(
        serde_json::to_value(&created).unwrap(),
        serde_json::from_str::<serde_json::Value>(include_str!(
            "fixtures/netease_domain/created_playlist.json"
        ))
        .unwrap()
    );

    let like: NeteaseLikeRequest =
        serde_json::from_str(include_str!("fixtures/netease_domain/like_request.json")).unwrap();
    assert_eq!(like, NeteaseLikeRequest::new(101, true));
    assert_eq!(
        serde_json::to_value(like).unwrap(),
        serde_json::from_str::<serde_json::Value>(include_str!(
            "fixtures/netease_domain/like_request.json"
        ))
        .unwrap()
    );

    let groups: NeteasePlaylistGroups =
        serde_json::from_str(include_str!("fixtures/netease_domain/playlist_groups.json")).unwrap();
    assert_eq!(groups.playlists.len(), 2);
    assert_eq!(
        groups.created_playlists[0]
            .creator
            .as_ref()
            .unwrap()
            .user_id,
        12
    );
    assert!(groups.collected_playlists[0].subscribed);

    let info: NeteasePlaylistInfo =
        serde_json::from_str(include_str!("fixtures/netease_domain/playlist_info.json")).unwrap();
    assert_eq!(info.name, "晚间混音");
    assert_eq!(info.track_count, 18);
    assert_eq!(info.creator.unwrap().user_id, 12);

    let page: NeteasePlaylistPage =
        serde_json::from_str(include_str!("fixtures/netease_domain/playlist_page.json")).unwrap();
    assert_eq!(page.songs[0].duration, 215.0);
    assert_eq!(page.total, 3);
    assert_eq!(page.page, 2);
    assert!(page.has_more);
}

#[test]
fn every_authenticated_domain_operation_requires_a_cookie() {
    let domain = NeteaseDomain::new(NeteaseAuth::default());
    let edit = NeteasePlaylistEditRequest::new(7, "晚间混音", None, None);
    let tracks =
        NeteasePlaylistTrackEditRequest::new(7, vec![101], NeteasePlaylistTrackOperation::Delete);

    let results = [
        block_on(domain.create_playlist("新歌单", 0, "NORMAL")).map(|_| ()),
        block_on(domain.delete_playlist(7)),
        block_on(domain.edit_playlist(&edit)),
        block_on(domain.make_playlist_public(7)),
        block_on(domain.edit_playlist_tracks(&tracks)),
        block_on(domain.like_song(NeteaseLikeRequest::new(101, true))),
        block_on(domain.fm_trash(101)),
        block_on(domain.user_created_playlists(12, 50, 100)).map(|_| ()),
        block_on(domain.user_collected_playlists(12, 50, 100)).map(|_| ()),
        block_on(domain.playlist_detail_page(7, 50, 100)).map(|_| ()),
        block_on(domain.likelist(12)).map(|_| ()),
        block_on(domain.daily_recommend()).map(|_| ()),
        block_on(domain.personal_fm()).map(|_| ()),
        block_on(domain.user_playlist_groups(12)).map(|_| ()),
        block_on(domain.playlist_info(7)).map(|_| ()),
    ];

    assert!(
        results
            .iter()
            .all(|result| *result == Err(AppError::Platform(AUTH_REQUIRED_MESSAGE.to_owned())))
    );
}

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    fn wake(_: *const ()) {}
    fn wake_by_ref(_: *const ()) {}
    fn drop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);

    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match Pin::new(&mut future).poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}
