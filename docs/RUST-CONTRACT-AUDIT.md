# Rust contract audit (S1-A03)

**审计范围（静态只读对照）**：Electron preload/main IPC、renderer 的 Zustand stores 与直接持久化 service/component keys、Rust model/service DTO、App hydration/writeback caller，以及已有 Rust tests/fixtures。没有修改生产代码，也没有运行 Cargo。主要来源：`electron/preload.ts`、`src/types/electron.d.ts`、`src/types/{index,backup,dataSync}.ts`、`src/stores/*.ts`、`src/services/{persistentStorage,backupStrategy,dataSync,downloadManager,webdavBackup,audioCache,cache,analytics,toggleSourceRegistry,backupBridge,neteaseCrypto}.ts`、`electron/{appDataStore,dataSync,lxSourceRuntime,main}.ts`、`src/{model,backup,sync,download,local_music,local_storage,desktop,lx_source,services,ui}/**`、相关 `tests/**`。

## 结论

1. **Rust 有对应 DTO/规则不等于 preload 已迁移**。`electron/preload.ts` runtime 暴露 101 个方法，renderer declaration 同名齐全；Rust 没有同形的 101-method facade。Rust UI 只通过部分 model/service 和少量页面调用，桌面窗口、桌面歌词、下载开始和 DataSync 等仍缺 host caller。
2. **主要 DTO 字段大体对齐，但有可观测的差异**：preload 内部 metadata / DataSync 声明比真实接口窄；`pushDataSyncSnapshot` runtime 是 fire-and-forget；备份服务与 renderer 的时间、排序、空值和 backupBridge 来源并不完全等价；local metadata 有 artist join 和 tag-container 差异。
3. **持久化 inventory 不是 17 个 renderer document**。Renderer 当前有 8 个 Zustand stores；`PERSISTED_DOCUMENT_NAMES`/`HYDRATED_DOCUMENTS` 还把 `window-state`、`global-shortcuts`、`webdav`/`analytics`/`misc` 等逻辑条目混在一起。实际 writer 另有 `webdav-config`、`sollin-analytics`、`data-sync-state`、`data-sync-device`、`desktop-lyrics`、`player-state` 等。Rust `UiSettingsState` 已覆盖 `ui` store 的全部 17 个 persisted 字段。
4. **跨运行时测试证据仍有限**。`tests/settings_state.rs` 会读取 `ui-settings-v9.json`，`storage_runtime/documents.json` 用于检查文档名称覆盖；备份、同步、下载和本地 metadata 尚未发现 TS/Rust 共用的 golden JSON。本次文档审计没有运行 Cargo 测试。

## 1. Electron preload public API inventory

`electron/preload.ts` runtime object 有 101 个方法；`src/types/electron.d.ts` 声明相同的 101 个名称。下表列出完整入口；括号内是 IPC channel（`on*` 为事件订阅并返回 unsubscribe），没有列出内部 `LX_SOURCE_PUBLIC_IPC` 常量本身。

| 组 | preload methods |
| --- | --- |
| window/system | `minimize` (`window:minimize`), `maximize` (`window:maximize`), `setMiniMode`, `setWindowAlwaysOnTop`, `setWindowOpacity`, `close`, `quit`, `isMaximized`, `getPlatform`, `getVersion`, `getCacheDirectory`, `pickCacheDirectory`, `getGlobalShortcutState`, `setGlobalShortcutConfig` |
| app store | `storeGet`, `storeGetSync`, `storeSet`, `storeSetSync`, `storeRemove`, `storeRemoveSync`, `storeGetMany`, `storeFlush`, `storeGetRootPath`, `storeOpenRootPath` |
| player/system events | `updatePlayerInfo`, `updatePlayerState`, `onPlayPause`, `onPrevious`, `onNext`, `onShowCloseDialog`, `getPlayerState`, `setPlayerState` |
| desktop/menu-bar lyrics | `updateLyric`, `syncDesktopLyrics`, `toggleDesktopLyrics`, `getDesktopLyricsStatus`, `getDesktopLyricsLockStatus`, `lockDesktopLyrics`, `unlockDesktopLyrics`, `onDesktopLyricsStatus`, `onDesktopLyricsLockStatus`, `toggleMenuBarLyrics`, `getMenuBarLyricsStatus`, `onMenuBarLyricsStatus`, `onLyricUpdate`, `onDesktopLyricsState`, `onDesktopLyricsTiming`, `onDesktopLyricsVisibility`, `onDesktopLyricsLock`, `onDesktopLyricsUnlock`, `setDesktopLyricsPosition`, `setDesktopLyricsIgnoreMouse`, `setDesktopLyricsInteractive`, `setDesktopLyricsLockStatus`, `setDesktopLyricsAlwaysOnTop`, `setDesktopLyricsHasShadow` |
| local music/metadata | `pickBackgroundImage`, `pickLocalMusicFolders`, `scanLocalMusicFolders`, `setLocalMusicTagPriority`, `getLocalSongMetadata`, `updateLocalSongMetadata`, `prepareLocalMusicPlayback`, `prepareRemoteMusicPlayback` |
| downloads | `getDownloadDefaultDirectory`, `pickDownloadDirectory`, `openDownloadDirectory`, `showItemInFolder`, `startSongDownload`, `cancelDownload`, `deleteDownloadTempFile`, `onDownloadEvent` |
| media/lyrics helpers | `resolvePlayUrl`, `fetchImageAsDataUrl`, `decodeTxLyric`, `decodeKwLyric`, `decodeKrcLyric` |
| LX source | `getLxSourceStatus`, `setLxSourceScriptPath`, `pickLxSourceScriptPath`, `importLxSourceScriptUrl`, `exportLxSourceBackupState`, `restoreLxSourceBackupState`, `setLxSourceAllowUpdateAlert`, `setLxSourceItemAllowUpdateAlert`, `setLxSourceActiveSource`, `removeLxSourceItem`, `consumeLxSourceUpdateAlerts`, `onLxSourceUpdateAlert`, `requestLxSource`, `httpRequest` |
| data sync | `getDataSyncStatus`, `getDataSyncSnapshot`, `updateDataSyncConfig`, `connectDataSyncClient`, `disconnectDataSync`, `refreshDataSyncCode`, `removeDataSyncDevice`, `pushDataSyncSnapshot`, `onDataSyncStatus`, `onDataSyncSnapshot` |

### Preload API → Rust counterpart and caller status

| Existing preload methods | Rust counterpart | Status at this boundary |
| --- | --- | --- |
| `minimize`, `maximize`, `setMiniMode`, `setWindowAlwaysOnTop`, `setWindowOpacity`, `close`, `quit`, `isMaximized`, `getPlatform`, `getVersion`, `getCacheDirectory`, `pickCacheDirectory` | `desktop::{WindowCommand,MiniModeState,SystemCapabilities,DesktopPlatform,DirectoryPicker}`; `JsonDocumentStore` root helpers | Pure window/platform and picker contracts exist, but there is no native window host adapter for the full API and no matching Rust version/cache-directory IPC. |
| `getGlobalShortcutState`, `setGlobalShortcutConfig`, `onPlayPause`, `onPrevious`, `onNext`, `updatePlayerInfo`, `updatePlayerState`, `getPlayerState`, `setPlayerState` | `desktop::GlobalShortcutConfig/GlobalShortcutStateDocument`; `playback` state and tray menu rules | Shortcut config and playback state models exist. No App-connected global shortcut registration, tray callback, or persisted player-state bridge is present. |
| `storeGet`, `storeGetSync`, `storeSet`, `storeSetSync`, `storeRemove`, `storeRemoveSync`, `storeGetMany`, `storeFlush`, `storeGetRootPath`, `storeOpenRootPath` | `local_storage::JsonDocumentStore`, `services::hydration::{DocumentSource,NativeDocumentSource,WebDocumentSource}`, `ui::app::persist_app_state` | Document read/write/flush and hydration/writeback rules exist. The generic Rust store is not exposed through an equivalent preload facade; `storeOpenRootPath` has no counterpart. |
| `updateLyric`, `syncDesktopLyrics`, `toggleDesktopLyrics`, `getDesktopLyricsStatus`, `getDesktopLyricsLockStatus`, `lockDesktopLyrics`, `unlockDesktopLyrics`, `onDesktopLyricsStatus`, `onDesktopLyricsLockStatus`, `toggleMenuBarLyrics`, `getMenuBarLyricsStatus`, `onMenuBarLyricsStatus`, `onLyricUpdate`, `onDesktopLyricsState`, `onDesktopLyricsTiming`, `onDesktopLyricsVisibility`, `onDesktopLyricsLock`, `onDesktopLyricsUnlock`, `setDesktopLyricsPosition`, `setDesktopLyricsIgnoreMouse`, `setDesktopLyricsInteractive`, `setDesktopLyricsLockStatus`, `setDesktopLyricsAlwaysOnTop`, `setDesktopLyricsHasShadow` | `lyrics::playback::{DesktopLyricsSettings,DesktopLyricsController,DesktopLyricsWindowState}` and `ui::components::lyrics::desktop_adapter::{DesktopLyricsAdapter,DesktopLyricsBackend}` | Controller/backend contract and recording test backend exist. No production native backend/App wiring; menu-bar lyrics, shadow and position APIs do not have an equivalent Rust host contract. |
| `pickBackgroundImage`, `pickLocalMusicFolders`, `scanLocalMusicFolders`, `setLocalMusicTagPriority`, `getLocalSongMetadata`, `updateLocalSongMetadata`, `prepareLocalMusicPlayback` | `desktop::DirectoryPicker`, `local_music::{service,metadata,state}`, `model::local_metadata`, `model::song::Song` | Core scan/metadata/tag DTOs exist. The Rust library page is not wired to the full directory picker, metadata editor, playback preparation or metadata IPC surface. |
| `getDownloadDefaultDirectory`, `pickDownloadDirectory`, `openDownloadDirectory`, `showItemInFolder`, `startSongDownload`, `cancelDownload`, `deleteDownloadTempFile`, `onDownloadEvent` | `download::{state,service,transport,files}` | Download task/state and native service exist, but no Rust host adapter maps the preload request/event/result DTOs or starts downloads from the UI. Existing `TransportEvent` is not the public preload event shape. |
| `prepareRemoteMusicPlayback`, `resolvePlayUrl`, `fetchImageAsDataUrl`, `decodeTxLyric`, `decodeKwLyric`, `decodeKrcLyric` | `playback` resolver rules, `lyrics::parse`, `music_api` and image/network services | Parsers and resolver rules exist, but the production playback resolver/host call path is not wired. No equivalent `fetchImageAsDataUrl` facade was found. |
| `getLxSourceStatus`, `setLxSourceScriptPath`, `pickLxSourceScriptPath`, `importLxSourceScriptUrl`, `exportLxSourceBackupState`, `restoreLxSourceBackupState`, `setLxSourceAllowUpdateAlert`, `setLxSourceItemAllowUpdateAlert`, `setLxSourceActiveSource`, `removeLxSourceItem`, `consumeLxSourceUpdateAlerts`, `onLxSourceUpdateAlert`, `requestLxSource`, `httpRequest` | `lx_source::{library,bridge,sandbox_runtime}` | Library/bridge/sandbox state machines exist. There is no full preload-equivalent host facade; URL/local import, raw-script persistence, HTTP bridge and the production sandbox caller remain separate gaps. |
| `getDataSyncStatus`, `getDataSyncSnapshot`, `updateDataSyncConfig`, `connectDataSyncClient`, `disconnectDataSync`, `refreshDataSyncCode`, `removeDataSyncDevice`, `pushDataSyncSnapshot`, `onDataSyncStatus`, `onDataSyncSnapshot` | `sync::{service,runtime,protocol}`, `model::data_sync` | Data and wire DTOs/runtime exist, but no `App`/settings caller or `data-sync-state` hydration mapping. Do not treat model round-trip tests as LAN app integration. |

### API boundary differences

- Runtime and `src/types/electron.d.ts` each have 101 names; the duplicate `Window` declaration in `electron/preload.ts` has 83 and omits 18: `getCacheDirectory`, `pickCacheDirectory`, `onDesktopLyricsTiming`, `onDesktopLyricsVisibility`, `pickBackgroundImage`, `getLocalSongMetadata`, `updateLocalSongMetadata`, `fetchImageAsDataUrl`, `getDataSyncStatus`, `getDataSyncSnapshot`, `updateDataSyncConfig`, `connectDataSyncClient`, `disconnectDataSync`, `refreshDataSyncCode`, `removeDataSyncDevice`, `pushDataSyncSnapshot`, `onDataSyncStatus`, `onDataSyncSnapshot`. These are scattered through the object rather than a contiguous first-83 prefix.
- `pushDataSyncSnapshot` calls `ipcRenderer.send`, so runtime returns `void`; renderer declaration says `Promise<void>` and `dataSyncService.pushSnapshot` awaits it. There is no acknowledgement path.
- The preload-local `updateDataSyncConfig` parameter omits `autoResolveSyncConflicts` and `conflictResolutionMode`, although renderer `DataSyncConfig` and the main handler support both. Preload-local DataSync event callbacks use `unknown`, while `src/types/electron.d.ts` declares status/snapshot types.
- Preload-local metadata aliases omit request `skipExternalFallback` and tag fields `tlyric`, `rlyric`, `lxlyric`. `src/types/index.ts`, `electron/main.ts`, and Rust `model::local_metadata` include them. The renderer declaration already uses the canonical `src/types/index.ts` DTO.
- Renderer declaration uses `any` for `getPlayerState`/`setPlayerState`, whereas preload-local declaration uses `unknown`; no renderer calls for those methods or `getVersion` were found in the source search.

## 2. Persisted document inventory and envelope rules

Zustand documents are stored as `{ state: ..., version: number }`; non-Zustand service documents are raw JSON. Electron's `appDataStore` may temporarily expose both the legacy top-level envelope and the newer `{ data: { state, version }, state, version }` canonical form; Rust `JsonDocumentStore` normalizes both. `undefined` object properties are omitted by JSON; explicit `null` is data.

### 2.1 Zustand documents (renderer `persist`)

| key | persisted fields (state) | version / Rust status |
| --- | --- | --- |
| `ui` | `theme`, `fontFamily`, `customFontDataUrl`, `globalFontSize`, `sidebarCollapsed`, `mainWindowAlwaysOnTop`, `currentView`, `homePlatform`, `homeScrollTop`, `closeBehavior`, `createPlaylistMode`, `lyricsPanelTab`, `lyricsLeftPanelCollapsed`, `lyricsPlayerMode`, `playerBackdropMode`, `amllLyricSettings`, `backgroundSettings` | TS version **9**. Rust `UiSettingsState` covers all 17 persisted fields with the same persisted key names; defaults include `theme: "dark"` and font size 16, clamped to 12–30. `ui-settings-v9.json` is consumed by `tests/settings_state.rs`; tests also pin the full key set and defaults. |
| `feature` | `dislikeRules`, `searchHistory` | version 1; Rust `FeatureState` matches fields and 20-item history behavior. |
| `source-switch` | `enabled`, `rememberToggleChoices`, `stages[]`, `platformOrder[]`, `platformEnabled`, `scriptOrder[]`, `scriptEnabled` | version 1; Rust `SourceSwitchSettings` matches names/order/defaults. Rust maps are `BTreeMap<String, Value>`; wire values must remain booleans. |
| `download` | `defaultDownloadDirectory`, `downloadDirectory`, `downloadFileNameRuleEnabled`, `downloadFileNameParts[]`, `downloadFileNameSeparator`, `saveExternalMetadataFiles`, `tasks[]` | raw Zustand version 0; Rust `DownloadState` matches. Both normalize parts, sanitize separator (12 UTF-16 units), sort newest `createdAt` first, cap 100. |
| `auth` | `isLoggedIn`, `loginType`, `userData`, `cookie`, `loginExpireTime`, `lastLoginTime`, `dailyRecommend`, `userPlaylists`, `likeSongIds` | raw Zustand version 0. Rust covers the document, but `NeteasePlaylistSummaryData` omits the renderer's optional `creator` object (`userId`, `nickname`, `avatarUrl`), so playlist cache round-trips can lose that field. Rust trims cookies, forces logged-out when blank, and sorts/dedupes `likeSongIds`; TS hydration preserves raw ordering/content. Backup restore also dedupes IDs but preserves TS insertion order and Rust sorts them. |
| `player` | `volume`, `isMuted`, `playMode`, `quality`, `preloadSongCount`, `autoTemporarySourceSwitch`, `audioEffects`, `audioOutputDeviceId`, `playlistId`, `playlistName`, `playlist` (each song without `url`), `currentSong` (without `url`) | raw Zustand version 0; Rust `PersistedPlayerState` matches field names and strips URLs. Runtime-only `isPlaying`, `currentTime`, `duration`, `isLoading`, output-device list and sleep timer are not persisted. |
| `user` | `favorites`, `favoriteSyncChanges`, `localFavorites`, `playlists`, `localPlaylists`, `onlinePlaylists`, `recentlyPlayed`, `playHistory`, `playlistSectionOrder` | raw Zustand version 0; Rust `UserLibraryState` reads/writes same envelope. Rust filters malformed entries and appends a moved playlist when `toId` is absent; TS treats missing target as a no-op. |
| `local-music` | `folders`, `songs`, `lastScannedAt`, `tagPriority` | raw Zustand version 0; Rust `LocalMusicState` matches and drops transient `isScanning`/`scanError`. Native folder sorting uses zh-CN ICU; WASM uses lexical sort. |

### 2.2 Service and host documents (actual keys)

| actual key | shape / owner | audit status |
| --- | --- | --- |
| `toggle-source` | `{ version: 1, entries: Array<["platform:id", Song]> }`, max 400 entries; sticky fallback songs may retain non-runtime song fields | Rust hydration list names it, but no typed Rust toggle-source model is present in this audit. Preserve tuple order and `Song` identity; do not turn it into a map with reordered entries. |
| `lx-source-config` | `{ activeSourceId, sources: [{ id, type: "local"|"url", path, url, importedAt:number(ms), allowShowUpdateAlert, scriptInfo }], scriptPath, scriptUrl, allowShowUpdateAlert }` | Rust `LxSourceLibrary::to_persisted/from_persisted` matches the config fields, but persisted imported URL sources do not include `rawScript`; backup state does. `importedAt` is epoch milliseconds here, while backup `addedAt` is ISO text. |
| `webdav-config` (**not** `webdav`) | `{ serverUrl, username, password, remoteDirectory }`; default directory `sollin_music_backups`; legacy `cyrene_music_backups` migrates | Rust WebDAV service reads/writes `webdav-config`; `PERSISTED_DOCUMENT_NAMES`/`HYDRATED_DOCUMENTS` list `webdav`, which is not the renderer key. This alias must be resolved before hydration/backup UI wiring. |
| `cache-settings` | raw `{ enabled:boolean, maxSizeMB:number }`; memory data cache only, settings persisted | Rust hydration list has the logical name and no typed settings DTO in the current model. Default `32` MB. |
| `audio-cache-settings` | raw `{ enabled:boolean, maxSizeMB:number }`; IndexedDB blobs/meta remain outside the JSON store | Rust hydration list has the logical name and no typed settings DTO in the current model. Default `512` MB. `cachedAt` in IndexedDB is epoch milliseconds. |
| `sollin-analytics` | raw `{ deviceId, platform, version, totalLaunches, totalPlayTime, totalUsageTime, songsPlayed, searchCount, sessionStart, lastActive, featuresUsed:{lyrics,favorites,playlists,download} }` | Rust `services::analytics::AnalyticsData` matches camelCase fields. Time counters are **seconds**; session/active timestamps are **epoch ms**. |
| `sollin-device-id` | raw string `device_<random>` | Rust analytics service reads the same key. It is not the logical `analytics` document and must not be silently renamed. |
| `data-sync-state` | raw `{ config, revision:number, snapshot:DataSyncSnapshotData|null }` (Electron main; legacy direct file archived) | Not in `PERSISTED_DOCUMENT_NAMES`/`HYDRATED_DOCUMENTS`; Rust sync runtime must consume this document or deliberately stage it outside generic hydration. |
| `data-sync-device` | raw `{ deviceId:string }` | Electron main's local device identity; omitted from the Rust hydration list and no equivalent persisted device document was found. |
| `cache-directory` | raw `{ path:string, platform:string }` | Host-only Electron setting; not in the 17-name Rust list. `getCacheDirectory` falls back to sessionData path. |
| `desktop-lyrics`, `player-state`, `global-shortcuts`, `window-state` | Electron-main documents; desktop lyrics and player state are raw runtime state, shortcuts have a typed Rust model, and window state has its own shape | These are host-owned documents rather than renderer Zustand stores. Rust has partial models, but Electron/Rust names and fields do not all match; see the window-state difference below. |
| `sollin-backup-bridge-online-favorites-v1` | raw `BackupSongRef[]` | Backup bridge compatibility cache; not in Rust 17-name list. |
| `sollin-backup-bridge-online-playlists-v1` | raw `BackupOnlinePlaylist[]` | Backup bridge compatibility cache; not in Rust 17-name list. |
| `sollin.netease.lyricSource.v1` | raw Netease lyric-source session object | Service-only; not in Rust 17-name list. |
| `netease_anonymous_token`, `netease_device_id` | raw strings generated by Netease crypto | Service-only; these exact keys use underscores and are not in the Rust 17-name list. |
| `netease-sidebar-fold-state` | raw sidebar fold state | Component-only; not in Rust 17-name list. |
| `misc` | **No current renderer writer found**; it is a reserved ledger name in Rust hydration/tests | Keep as an explicit empty/reserved document until an owner defines its schema; do not fabricate a Rust DTO. |

### 2.3 Direct browser storage and compatibility files

These values bypass the Zustand document list. They are still persisted renderer state and must either retain their storage route or be explicitly migrated:

| storage | keys / stores | current use |
| --- | --- | --- |
| `localStorage` UI preferences | `mini-player-window-frame`, `mini-player-card-opacity`, `lyrics-font-size`, `lyrics-text-align`, `lyrics-line-spacing`, `lyrics-show-word`, `lyrics-show-translation`, `lyrics-show-roman`, `lyrics-color-settings`, `local-music-song-sort` | Mini-player frame/opacity, lyric appearance and display options, local-song sorting. |
| `localStorage` app state | `desktop-lyrics-v3-settings`, `sollin-skip-update`, `sollin-dismissed-github-announcement` | Desktop lyrics overlay settings, update suppression, and announcement dismissal. |
| Mineradio `localStorage` | `mineradio-lyric-layout-v1`, `mineradio-free-camera-v1`, `mineradio-controls-auto-hide-v1`, `mineradio-local-beatmaps-v1`, `mineradio-local-beatmap-prefs-v1`, `mineradio-user-capsule-auto-hide-v1`, `mineradio-playlist-panel-pinned-v1`, `mineradio-fx-fab-auto-hide-v1`, `mineradio-user-fx-archives-v1` | Visualizer layout, camera, controls, local beatmaps/preferences, panel toggles, and user FX archives. |
| IndexedDB | `Sollin` / `Sollin_local_music_store` (`local-music-storage`, legacy migration source); `sollin-audio-cache` (`audio-files`, `cache-meta`); `mineradio-custom-background-v1` (`media`) | Local music was historically stored through localforage before migration to the `local-music` document; the other stores hold cached audio/blob data and custom visualizer backgrounds. `cachedAt`/`savedAt` timestamps are epoch milliseconds. |
| Electron private file | `data-sync-lx-compat.json` | LX Music compatibility server/client keys and snapshots; separate from appDataStore JSON documents and Rust's generic hydration set. |

**Ledger mismatch:** `src/local_storage.rs` and `src/services/hydration.rs` advertise 17 startup names, including `webdav`, `analytics`, and `misc`; current writers use `webdav-config`, `sollin-analytics`, and `sollin-device-id`. Several host/service documents and the direct browser stores above are outside that array. Treat the 17-name array as a startup set, not a complete on-disk inventory.

## 3. Backup golden contract

The JSON below summarizes the current nested `WebDavBackupData` shape. Rust's `backup_model`, `backup_parse`, and `backup_build` tests use separate inline values; no shared TS/Rust golden file or TS test fixture currently exercises this example byte-for-byte.

```json
{
  "schemaVersion": 1,
  "createdAt": "2026-12-24T00:00:00.000Z",
  "appVersion": "1.3.8",
  "platform": "linux",
  "includedItems": ["onlineFavorites", "onlinePlaylists", "neteaseCookie", "lxSources"],
  "summary": {
    "localFavoritesCount": 0,
    "localPlaylistsCount": 0,
    "onlineFavoritesCount": 1,
    "onlinePlaylistsCount": 1,
    "collectedOnlinePlaylistsCount": 1,
    "customOnlinePlaylistsCount": 0,
    "settingsCount": 0,
    "lxSourceCount": 1,
    "hasNeteaseCookie": true
  },
  "data": {
    "localFavoriteSongIds": [],
    "localPlaylists": [],
    "onlineFavorites": [{"source":"wy","songId":"42","addedAtMs":1798070400000,"name":null,"artist":null,"album":null,"cover":null,"durationMs":null}],
    "onlinePlaylists": [{"id":"local-1","name":"Mix","description":null,"songs":[],"externalSource":"tx","externalType":"playlist","externalId":"p-1","createdAtMs":1798070400000,"updatedAtMs":1798070400000}],
    "settings": [],
    "neteaseCookie": "MUSIC_U=...",
    "lxSources": [{"id":"lx-1","info":{"name":"source","description":null,"version":null,"author":null,"homepage":null,"rawScript":"module.exports = {}"},"addedAt":"2026-12-24T00:00:00.000Z","isActive":true,"allowShowUpdateAlert":true}],
    "activeLxSourceId":"lx-1"
  }
}
```

- Export selection is ordered `onlineFavorites`, `onlinePlaylists`, `neteaseCookie`, `lxSources`. A non-empty selection is required. `localFavoriteSongIds`, `localPlaylists` and ordinary `settings` are deliberately cleared and are **not restorable** by the current product contract.
- `BackupSongRef`/`BackupOnlinePlaylist` optional strings use nested Rust options: absent property remains absent; explicit JSON `null` remains explicit `null` on round-trip. `neteaseCookie` and `activeLxSourceId` are ordinary nullable fields and serialize `null` when empty.
- Source aliases map `netease|wy`, `qq|tx`, `kuwo|kw`, `kugou|kg`, `migu|mg`; local songs are rejected from online backup refs. Song duration is seconds in `Song`, but `durationMs` in backup (TS multiplies by 1000; Rust does the same).
- **Remaining parity gaps:** Both builders sort favorites by descending `addedAtMs` and use the export clock for entries without a prior timestamp; Rust does not read or update the TS `sollin-backup-bridge-online-favorites-v1` / `...online-playlists-v1` compatibility documents, so bridge-only metadata and historical timestamps are not part of its input. TS can preserve a bridge playlist's original `createdAtMs` and `updatedAtMs`; Rust derives both from `OnlinePlaylist.importedAt`. Restore in both implementations filters `likeSongIds` to `source == "wy"`; Rust then sorts/dedupes IDs while TS preserves first-seen order. Rust's low-level `apply_restore` deliberately leaves restored cookies logged out; the async `apply_restore_with_cookie_verification` and `restore_to_store_with_cookie_verification` paths validate against the account API before persisting the final auth state, matching the renderer's validation step. Callers must use a verified restore path when the cookie selection is enabled.

## 4. DataSync golden contract

The wire message is identical at the top level:

```json
{"type":"snapshot","snapshot":{"revision":7,"sourceId":"device-a","sourceName":"Desktop","updatedAt":1734912000000,"data":{"user":{"favorites":[],"playlists":[],"onlinePlaylists":[],"recentlyPlayed":[],"playHistory":[],"playlistSectionOrder":["custom","local","online"]},"feature":{"dislikeRules":"","searchHistory":[]},"ui":{"theme":"dark","fontFamily":"","customFontDataUrl":"","globalFontSize":16,"closeBehavior":"ask","backgroundSettings":{},"lyricsPlayerMode":"default","playerBackdropMode":"dynamic"},"download":{"downloadFileNameRuleEnabled":false,"downloadFileNameParts":["artist","title"],"downloadFileNameSeparator":"-","saveExternalMetadataFiles":false},"sourceSwitch":{"enabled":true,"rememberToggleChoices":true,"stages":[{"id":"origin","enabled":true},{"id":"findMusic","enabled":true},{"id":"scripts","enabled":true}],"platformOrder":["kuwo","kugou","migu","netease","qq"],"platformEnabled":{"netease":true,"qq":true,"kuwo":true,"kugou":true,"migu":true},"scriptOrder":[],"scriptEnabled":{}}}}}
```

- `DataSyncSnapshotData` fields and nested names match `src/types/dataSync.ts` and `src/model/data_sync.rs`; snapshots intentionally exclude local audio/library, WebDAV config, cookies, auth, playback URLs and `localFavorites`.
- `revision`, `updatedAt`, `connectedAt`, `lastSeenAt`, and ping `at` are JavaScript epoch **milliseconds**. `serverPort` is an integer on the wire although Rust stores it as `f64` for the model.
- Arrays preserve order (`playlistSectionOrder`, stages, platform/script order, history); map key order is not semantic. Rust `BTreeMap` may emit map keys lexicographically even when Electron insertion order differs.
- `globalFontSize` is optional in TS and `Option<f64>` in Rust. Omitted input stays absent until TS/Rust clone defaults it to `16`; explicit `null` is accepted by Rust as `None` but is outside the TS type. `lastError` is nullable and is emitted as `null`.
- `DataSyncWireMessage` (`snapshot`, `ping`, `pong`) uses lowercase `type`; `pong.at` is the same millisecond clock.
- **Port gap:** Electron `dataSyncShared.ts` defaults to **23332**; renderer `src/types/dataSync.ts` defaults to **9527**; Rust deliberately names both (`ELECTRON_DEFAULT_DATA_SYNC_PORT=23332`, `RENDERER_DEFAULT_DATA_SYNC_PORT=9527`). The host/facade must choose one per entry point and never silently use the renderer default for Electron.

## 5. Download golden contract

Renderer → preload `startSongDownload` payload:

```json
{
  "taskId":"task-1","source":"https://example.test/song.mp3","sourceType":"remote","targetDirectory":"/downloads",
  "song":{"title":"Song","artist":"Artist","album":"Album","songId":"42","quality":"320k"},
  "lyricData":{"lyric":"[00:01.00]line","tlyric":"翻译","rlyric":"romanized","lxlyric":"[00:01.00]<0,500>line"},
  "lyrics":"[00:01.00]line","coverUrl":null,
  "fileNameRule":{"enabled":true,"parts":["artist","title"],"separator":" - "},
  "saveExternalMetadataFiles":false
}
```

Main/event/result fields are stable: event `{taskId,status,progress,filePath?,error?,warning?}` with status `pending|downloading|completed|failed`; result `{taskId,filePath,warning?,metadataEmbedded}`. `progress` is `0..100`. Task persisted fields are the same camelCase DTO in Rust (`quality`, `filePath/error/warning` omitted when absent; task timestamps are ISO-8601 strings). Temporary file is `<taskId>.download`; warning after a successful audio rename does not change `completed`.

Rust splits `lyricData` into `lyrics`, `translation`, `romanization`, `word_timed_lyrics` before writing tags. Filename parts and separator normalization match TS for ordinary input (dedupe, remove Windows-invalid characters, replace `|` with full-width `｜`, limit to 12 UTF-16 units). At a truncation boundary that splits a supplementary Unicode character, JS `slice(0, 12)` can retain a lone surrogate while Rust stops before that character. No file path, source URL or cover bytes are persisted in the task document.

## 6. Local metadata golden contract

```json
{
  "filePath":"/music/track.flac",
  "rootFolderPath":"/music",
  "skipExternalFallback":true,
  "tags":{"title":"Track","artist":"Artist","album":"Album","albumArtist":"Album artist","trackNo":4,"trackTotal":9,"lyrics":"[00:01.00]line","tlyric":"翻译","rlyric":"romanized","lxlyric":"[00:01.00]<0,500>line"}
}
```

`LocalSongMetadataDetail` fields match camelCase Rust model: `song`, `filePath`, `fileName`, `directoryPath`, optional `rootFolderPath/fileSize/modifiedAt/cover/format/codec/bitrate/sampleRate/bitsPerSample/lossless`, and `tags`. `duration` and `Song.duration` are **seconds**; `modifiedAt` is ISO-8601 text (Electron includes milliseconds). `fileSize` is bytes; `bitrate` is bits/second; sample rate and bit depth are Hz/bits.

Known behavior differences:

- Electron `getRawLocalSongTags` supports TagLib lyric extras for ID3, Xiph, MP4 and ASF. Rust currently reads/writes ID3, Xiph and APE extras; MP4/ASF custom lyric fields are not represented by the Lofty implementation (see `docs/RUST-REFACTOR-STATUS.md`).
- Electron metadata update writes primary tags and `lyrics`; Rust writes `tlyric`, `rlyric`, `lxlyric` as well. This is an intentional capability expansion only if the Rust UI explicitly advertises it.
- When multiple artist tags exist, Electron joins `common.artists` with `", "`; Rust joins multiple tag values as `"a, b & c"`. Choose one artist join rule before asserting byte-for-byte metadata parity.
- The public preload-local aliases omit `skipExternalFallback` and lyric extras even though main/renderer/Rust accept them (see §1).

## 7. Wire semantics checklist

| topic | established contract |
| --- | --- |
| absent vs null | JSON omission means “not supplied”; explicit `null` is preserved for backup nested options, online-playlist optional strings, cookies and active LX id. Do not collapse `Option<Option<T>>` to one `Option<T>` in backup DTOs. |
| camelCase | All public JSON uses camelCase (`songId`, `createdAtMs`, `lastSyncError`, etc.); Rust `#[serde(rename_all="camelCase")]` is required. Enum literals are lower-case or explicitly renamed (`wy`, `tx`, `320k`, `merge_local_remote`). |
| array ordering | Significant for favorites/history/playlists, backup included items, source-switch order, sync stages and download task recency. Maps are key/value sets; Rust `BTreeMap` output order is lexical. |
| time units | Epoch milliseconds: backup `addedAtMs/createdAtMs/updatedAtMs`, DataSync clocks, auth `lastLoginTime/loginExpireTime`, analytics `sessionStart/lastActive`, LX internal `importedAt`, cache `cachedAt`. ISO strings: download task timestamps, local `modifiedAt`, WebDAV/LX backup `addedAt`, online playlist `importedAt/lastSyncedAt`. Seconds: `Song.duration`, local metadata duration, player currentTime/duration, analytics usage/play counters. |
| numeric ids | Public `Song.id`/backup `songId` are strings; Netease `likeSongIds` remain numbers. Backup `localFavoriteSongIds` is a number array in the schema, even when parsing legacy string-like values. |
| error/unsupported | Electron IPC rejects for invalid path/transport; nullable helpers (`resolvePlayUrl`, `fetchImageAsDataUrl`) return `null`. Web capability absence must be explicit; no fake success fallback. |

## 8. Gaps to carry into the migration ledger

1. Reconcile the Rust startup document array with actual keys: `webdav` → `webdav-config`; `analytics` → `sollin-analytics` plus `sollin-device-id`; decide whether `data-sync-state`, `data-sync-device`, `cache-directory`, `player-state`, `desktop-lyrics`, and `data-sync-lx-compat.json` are hydrated or host-owned. Keep the direct `localStorage`/IndexedDB inventory visible to migration planning.
2. Add the missing optional `creator` object to Rust's `NeteasePlaylistSummaryData` or explicitly accept loss of creator metadata when rewriting `auth`.
3. Align `window-state`: Electron writes `alwaysOnTop`, `opacity`, and `miniBounds`; Rust reads/writes `mainWindowAlwaysOnTop` and `mainWindowOpacity`, and has no persisted `miniBounds`. Its runtime `MiniModeState` does contain mini bounds, but does not bridge this persisted document shape.
4. Select and publish the DataSync Electron port (23332) versus renderer compatibility port (9527); add the choice to the host contract.
5. Connect the backup bridge documents to Rust backup import/export if their retained metadata and timestamps are part of the migration; preserve Rust's verified cookie-restore route and choose an `likeSongIds` ordering contract.
6. Publish one metadata DTO (including `skipExternalFallback`, `tlyric`, `rlyric`, `lxlyric`) and resolve MP4/ASF extra lyric support plus multi-artist joining.

