# Rust 重构工作单元与协作边界

**执行状态：进行中；** 总体技术基线已由用户确认，详细契约见 [`RUST-REFACTOR-BASELINE.md`](./RUST-REFACTOR-BASELINE.md)。每个工作单元由一名独立子代理负责完整交付其模块；同一时段最多三名子代理并行，依赖未稳定时只并行做独立模块，不猜测共享接口。子代理不得改写旧 TypeScript 实现、越界重命名公开字段或删除功能；主代理负责共用模型、集成、验收和旧实现退役。

## 29 个工作单元

| # | 子代理负责模块 | 边界与主要旧实现 | Rust 交付边界 | 完成验收 |
| --- | --- | --- | --- | --- |
| 01 | Rust 工程基础与共享模型契约 | `src/types/index.ts` 及当前 `rust/**` | `Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `src/error.rs`, `src/model/**` | 建成可运行 library/test 工程，预置 Dioxus Desktop/Web 目标依赖；全量领域模型和 `AppResult` 类型化错误；camelCase、可选/空值、enum JSON 往返测试 |
| 02 | 歌曲身份与播放队列规则 | `src/utils/songIdentity.ts`、`src/stores/playerStore.ts` 的队列纯规则 | `src/domain/song_identity.rs`, `src/playback/queue.rs` | 顺序/列表循环/单曲/随机、空队列和本地路径身份对照测试 |
| 03 | 歌词解析与格式转换 | `src/services/lyricSource/parsers.ts`、`src/utils/*LyricConverter.ts`、TTML 工具 | `src/lyrics/parse/**`, `src/lyrics/convert.rs` | LRC/KRC/QRC/YRC/TTML 现有输入样例的时间戳、翻译/罗马音/逐词结果一致；歌词网络请求与解密由 #05 独占 |
| 04 | 播放资源、音频缓存 | `src/services/songPlayback.ts`、`audioCache.ts`、`cache.ts` | `src/playback/resource.rs`, `cache.rs` | URL/本地资源决策、缓存 key/过期/清理规则与旧行为一致 |
| 05 | 在线音乐平台与歌词服务 API | `src/services/api.ts`、`official*Api.ts`、`src/services/lyricSource/{kugou,qq,netease}.ts`、`qmCrypto.ts`、`src/vendor/lxmusic/**musicSdk` | `src/music_api/**`, `src/lyrics/providers/**` | 五平台歌曲/专辑/歌单/评论/歌词请求参数、签名/解密/响应映射、空结果/失败和缓存策略逐接口对照；在线歌词 provider 覆盖酷狗/QQ/网易云/酷我/咪咕 |
| 06 | 网易云认证及加密 | `neteaseAuth.ts`、`neteaseCrypto.ts`、`authStore.ts` | `src/netease/**` | 加密签名与请求参数黄金样例一致；认证/注销和失败行为一致 |
| 07 | 本地音乐扫描与曲库状态 | `localMusicStore.ts`、本地曲库服务和页面调用 | `src/local_music/library.rs` | 文件枚举、筛选、稳定身份、增量刷新和排序与旧规则一致 |
| 08 | 标签读取、编辑与元数据 | `electron/main.ts` 中标签/扫描逻辑及 `node-taglib-sharp` 调用 | `src/local_music/metadata.rs` | 支持格式字段映射、封面/歌词/标签读写与回读样例一致 |
| 09 | 播放状态、音效与定时停止 | `playerStore.ts`、`playerCore.ts`、`src/utils/audioEffects.ts`、`sleepTimerStore.ts` | `src/playback/engine.rs`, `effects.rs`, `sleep_timer.rs` | start/stop/seek/error、切歌竞态、均衡/混响/空间音频/响度均衡、播放速率、定时停止与恢复边界均有对照证据 |
| 10 | 下载任务 | `downloadManager.ts`、`downloadStore.ts` 与主进程下载 IPC | `src/download/**` | 命名规则、队列状态、取消/失败与歌词/封面输出一致；标签写入必须调用 #08 的真实元数据模块 |
| 11 | 存储与备份策略 | `persistentStorage.ts`、`backupStrategy.ts`、`backupBridge.ts` | `src/local_storage.rs`, `src/backup.rs` | `~/.lilt` 文件名、JSON 字段、迁移/备份选择和导入导出兼容 |
| 12 | WebDAV 备份 | `webdavBackup.ts` | `src/webdav.rs` | URL/认证/PROPFIND/上传下载与错误反馈遵守既有协议 |
| 13 | 局域网同步协议 | `electron/dataSync*.ts`、`src/services/dataSync*.ts` | `src/sync/**` | 主机/客户端消息格式、验证、冲突和 lx-music 兼容行为一致 |
| 14 | LX 音源运行时与管理 | `src/services/lxSource.ts`、`electron/lxSourceRuntime.ts`、`lxSourcePreload.ts`、`lxSourceShared.ts` 与 `preload.ts` 的 LX bridge | `src/lx_source/**`, `src/ui/components/lx_runtime.rs`；通过 #17 的 Dioxus WebView IPC 和 `document::eval` 建立沙箱 iframe；不拥有 Tao/Wry/WebView 本体 | 单一 app UI event loop 中实际创建、注入脚本、调用/响应、重载、销毁；真实代表性 LX JS fixture 覆盖导入/执行/切源/HTTP；`EVENT_NAMES`、`request/send/on`、crypto/Buffer/zlib 与 callback/error 一致；同时验收 source add/import/remove/switch、读取 #16 定义的 global/per-source update-alert preferences、alert consumption 和 backup export/restore。JavaScript 不扩展到播放器、页面或领域业务实现 |
| 15 | 用户库、歌单及业务规则服务 | `userStore.ts`、`sharedOnlinePlaylistImport.ts`、`onlinePlaylistAutoUpdate.ts`、`findMusic.ts`、`dislikeRules.ts`、`playbackProgressStore.ts`、`featureStore.ts`、收藏/历史/登记服务 | `src/library.rs`, `src/library_rules.rs` | 本地歌单 CRUD/排序、在线歌单导入/转换/自动刷新、跨源匹配、不喜欢规则、收藏/历史、**搜索历史**及播放进度的结果/触发条件与旧规则一致 |
| 16 | 设置状态与数据服务 | `src/stores/sourceSwitchSettingsStore.ts` 及其它非 `uiStore.ts` 的设置数据服务 | `src/settings/**` | Source Switch 和其它设置字段/键/默认值、更新/恢复与现有持久化契约一致；提醒偏好由本单元生产；不拥有任何 UI store/page/component |
| 17 | Rust UI 框架和应用壳 | `App.tsx`、`main.tsx`、`Layout.tsx`、`vite.config.ts` | `src/main.rs`、`src/ui/app.rs`（Route/Shell）、`src/ui/mod.rs`、`assets/app.css`；后续 Web Media Session 单放 `src/ui/media_session.rs` | Desktop/Web 入口可构建；路由框架显式提供 route/navigation/outlet contract；全局样式和 Web Media Session 曲目/位置/播放状态/actions 与旧行为等价；不拥有 Cargo/CI 配置 |
| 18 | 播放器、歌词、评论与视觉音效 UI | `Player.tsx`、`MiniPlayer.tsx`、`CommentSection.tsx`、`components/player/**`、`desktopLyrics.tsx`、`src/components/AudioVisualizer.tsx`、`src/components/player/FluidBackdrop.tsx`、`src/vendor/mineradio/**` | `src/ui/components/player/**`、`src/ui/components/lyrics/**`、`src/ui/components/comments.rs` | 播放控制、歌词时间与桌面歌词、评论/分页/热门评论、可视化/流体背景、Mineradio 配置和主要交互与旧实现一致；评论面板是供 #17/#20/#21 调用的共享组件 |
| 19 | 在线发现与搜索页面 | `Home.tsx`、`Search.tsx`、`PlaylistExplore.tsx` | `src/ui/pages/discovery.rs`, `search.rs`, `src/ui/components/discovery/**` | 首页推荐、搜索（含聚合/分页）、歌单广场在支持的平台逐目标验证；搜索历史复用 #15 |
| 20 | 榜单和在线资源详情页面 | `Toplist.tsx`、`ToplistDetail.tsx`、`ArtistDetail.tsx`、`AlbumDetail.tsx`、`OnlineAlbumDetail.tsx`、`OnlinePlaylistDetail.tsx` | `src/ui/pages/toplist.rs`, `online_detail.rs`, `src/ui/components/online_detail/**` | 五平台榜单/歌手/专辑/歌单详情完整旧流程、分页/空态/错误状态逐项对照 |
| 21 | 网易云登录与专属页面 | `NeteaseHome.tsx`、`NeteasePlaylistDetail.tsx`、`DailyRecommend.tsx`、`PersonalFM.tsx`、`LoginModal.tsx`、`MvPlayerModal.tsx` | `src/ui/pages/netease.rs`, `src/ui/components/netease/**` | 登录/账号/云歌单/每日推荐/FM/MV 的完整旧流程与错误状态逐项对照；服务调用 #06 |
| 22 | 本地库和收藏页面 | `Library.tsx`、`LocalMusic.tsx`、`Favorites.tsx`、`LocalFavorites.tsx` 及本地音乐列表/标签模态框 | `src/ui/pages/local_library.rs`, `favorites.rs`, `src/ui/components/library/**` | 扫描/曲库/收藏/标签编辑完整页面流程；Desktop 文件能力只在 Desktop 验收，Web 保留原能力边界；调用 #07/#08/#15 |
| 23 | 歌单、最近播放和下载页面 | `PlaylistDetail.tsx`、`MyOnlinePlaylistDetail.tsx`、`Recent.tsx`、`Downloads.tsx` 及歌单创建/导入、下载列表组件 | `src/ui/pages/playlists.rs`, `downloads.rs`, `src/ui/components/playlists/**` | 本地/在线歌单、最近播放、下载页面逐项验收；Desktop 下载能力只在 Desktop 验收，Web 保留原行为边界；调用 #10/#15 |
| 24 | 设置页面 UI | `Settings.tsx`、`SettingsModal.tsx`、`SourceSwitchSettingsPanel.tsx`、数据/外观/音频/快捷键相关设置组件 | `src/ui/pages/settings.rs`, `src/ui/components/settings/**` | 各类设置操作调用 #16 状态接口；Web/Desktop 对能力支持范围和旧行为相同 |
| 25 | 桌面窗口与系统控制 | `electron/main.ts` 窗口/托盘/快捷键/关闭行为/系统媒体 | `src/desktop/**`，使用 Dioxus Desktop 已有 Tao/Wry 主窗口和事件循环 | 不另建 native WebView host 或第二 event loop；单实例、托盘、桌面原生媒体控制、快捷键、窗口模式/置顶/透明度/桌面歌词窗口和关闭行为与旧版一致；Web Media Session 由 #17 验收 |
| 26 | 更新、公告和分析 | `githubUpdate.ts`、`githubAnnouncement.ts`、`analytics.ts`、`UpdateModal.tsx`、`GithubAnnouncementModal.tsx` | `src/services/updates.rs`, `announcements.rs`, `analytics.rs`、`src/ui/modals/updates.rs`, `announcements.rs` | Release 检查及正确平台资产选择、公告加载/关闭及 fingerprint 已读处理、更新/公告弹窗和分析事件按现有条件/失败行为一致；由 #17 在全局 shell mount，不共同改 shell 文件 |
| 27 | 工程、打包与覆盖门禁 | Cargo/Dioxus 构建配置、`package.json` 和 `.github/workflows/**` | `rust/dioxus.toml`、覆盖脚本、CI/打包配置；Cargo manifest 修改先与 #01 协调 | Desktop/Web 构建可复现；此单元是唯一 coverage command/script 生产者，按 `.coverage-thresholds.json` 的 lines/branches/functions/statements **100%** enforced；当前/目标平台依赖与流水线有实际可运行证据 |
| 28 | 跨页面共享 UI 组件 | `SongRow.tsx`、`VirtualSongList.tsx`、`ui/CoverImage.tsx`、`ui/ExpandableSearch.tsx`、通用 Tooltip/Toast/UI primitives、跨页通用模态组件（排除歌单专属 modal） | `src/ui/components/shared/**` | 复用调用方的 song/actions/navigation/media contract 稳定；组件状态/无障碍/空态/交互等价；只提供共享组件，不迁页面或播放器专属组件 |
| 29 | 全量集成和旧栈退役 | 全模块集成、README 和构建入口 | 最终跨模块修复、迁移对照和旧 TypeScript/Electron 文件退役 | 功能流程文档/README 每项有 Rust 对应与通过证据；无生产路径依赖旧实现；历史数据/协议向后兼容；回归、平台构建及覆盖门槛全通过 |

## 调度规则

1. #01 先建立 Cargo 工程及 shared error/model contract，是 `Song`、`SongPlatform`、播放器和持久化 DTO 的唯一生产者；在主代理核验模型字段与 JSON 回环前，其它单元不得自行定义这些共享结构。#02–#27 在该 foundation 验证可用后开始 Rust TDD，不等 #27 才有工程。
2. #02/#04/#09 在播放领域按单一 `src/playback/**` 所有权串行交付；#07/#08 在本地音乐领域通过共享模型确认后交付；#11/#12 输出不同的根模块文件，避免共同写 storage facade；#10 使用 #08 的标签 API，不重复实现。
3. Dioxus Desktop（#17/#25）拥有唯一原生 WebView 与 Tao UI 线程；#14 在该 WebView 内以 `sandbox="allow-scripts"` iframe 运行用户脚本，并通过 Dioxus `document::eval` RPC 通信，不另建事件循环或隐藏原生窗口。#17 负责 iframe 容器和初始化挂载点；#14 负责 `lx` 脚本 API 与 RPC 请求处理。#14 先稳定 preload API 和错误回调语义，再向 #05 提供稳定音源接口。音源更新提醒的设置值由 #16 定义和持久化；#14 读取该设置、处理提醒请求并提交提醒消费事件。
4. 页面按业务域拆给 #19–#24；#17 在 #01 后稳定 route/navigation/event contract 后交由消费者使用。#17 只拥有壳/路由/启动流程、全局样式和 Web Media Session，不得改页面业务组件；#15 独占 `uiStore.ts` 的全部持久化和运行时字段，#16 只拥有独立设置 store/service，#24 只拥有设置 UI；#22/#23 明确按 Desktop/Web 区分现有文件/下载能力。#18 唯一生产 CommentSection，由其它页面/壳作为消费者。#28 是跨页面共享列表/搜索/封面/菜单/模态组件唯一生产者，页面单元等待它的稳定 props/actions/navigation API 后只消费。更新/公告服务和 modal 由 #26 生产，全局显示状态与 mount 由 #17 控制，不共同改 shell 文件。#25 只拥有系统集成，#27 只拥有构建和覆盖门禁，#29 只在所有前置单元通过后执行集成及删除旧入口。
5. 每位代理只写表格中的目标路径；有共享改动先由主代理协调，禁止并行改同一文件。#10 不复制 #08 标签实现；#19–#24 使用已稳定服务 API，不自行改服务契约；#19–#24 还依赖 #28 共享 UI contracts，未稳定时只做界面/调用核对而不自造通用组件。发现共享 route contract 缺失时由 #17 生产后再由消费者接入。
6. 每单元按 TDD 实施：读实际旧代码/调用者 → 写失败测试 → 完成 Rust 实现 → `cargo fmt --check`、`cargo test`、`cargo clippy --all-targets -- -D warnings` → 主代理检查 diff 与契约 → 记录差异及结论。全量覆盖验收从 `.coverage-thresholds.json` 读取标准，lines/branches/functions/statements 均为 100%；#27 是 Rust 可执行 coverage command 唯一生产者并使门槛成为可运行阻断项。
7. 子代理报告必须指明真实旧入口、目标文件、测试命令与结果、剩余调用/集成依赖；主代理对照实际改动接受或返修。每个 UI 工作单元给出全页和所有目标的具体验收清单。Rust/JS 边界限于用户输入 LX 脚本及其现有 `lx` 兼容 bridge。
