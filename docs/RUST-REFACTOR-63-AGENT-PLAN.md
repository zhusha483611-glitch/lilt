# Rust 重构协作分工（74 个工作单元）

**状态：** 分波推进；本表将 `docs/RUST-REFACTOR-WORK-UNITS.md` 中的 29 个较粗模块边界细化为 74 个工作单元，不代表 74 项均已启动或完成。每项的交付状态以实际产物经主代理对照旧代码、测试和调用关系接受为准。本轮 31 个 agents 的职责与动态进度集中记录在 `docs/RUST-REFACTOR-STATUS.md`，本表保留模块边界和验收标准。运行环境最多容纳主代理加 3 名工作代理，因此采用串行依赖、最多 3 人并行的滚动波次。所有负责人遵守既有 `AGENTS.md`、基线和 TDD 约束，不改变功能、持久化结构或外部协议。

| # | 负责人模块 | 独占边界 | 验收标准 |
|---:|---|---|---|
| 01 | Rust 工程、错误边界与模块注册 | `Cargo.toml`, `src/error.rs`, `src/lib.rs`, `src/playback/mod.rs` | desktop/web crate 可编译；唯一负责 Cargo manifest、crate root 和 playback 子模块注册。其他工作单元提交 Cargo/root/playback 变更需求，由本单元在实现存在时注册；其余父模块 registry 按表中对应 owner 管理；`Result` 错误分类可被真实调用者使用，不更改用户可见错误语义 |
| 02 | 歌曲与平台 DTO | `src/model/song.rs` | 对照 `src/types/index.ts`，JSON 字段、enum 字面量、optional/null 与 LX 元数据往返一致 |
| 03 | 曲库/歌单 DTO | `src/model/catalog.rs` | 搜索、专辑、歌手、榜单、歌单 DTO 与旧 JSON 结构往返一致 |
| 04 | 用户/认证 DTO | `src/model/user.rs` 及对应认证 DTO | 用户和偏好字段、枚举字面量及省略字段遵守旧数据契约 |
| 05 | 播放器/音效 DTO | `src/model/player.rs` | 播放模式、音质、均衡器/效果字段及 JSON 值和旧 store 一致 |
| 06 | 评论与歌词 API DTO | `src/model/lyrics_comments.rs` | 评论树、时间、分页和歌词数据 JSON 字段保持兼容 |
| 07 | 本地元数据 DTO | `src/model/local_metadata.rs` | Electron 旧 request/result/tag 字段映射与 JSON 往返一致 |
| 08 | API 统计 DTO | `src/model/api_stats.rs` | API envelope、每日统计和嵌套字段与旧接口一致 |
| 09 | 播放身份规则 | `src/domain/song_identity.rs` | `(id, platform)` 与 localPath 身份边界和旧 `songIdentity.ts` 对照一致 |
| 10 | 队列规则 | `src/playback/queue.rs` | 列表/单曲/随机循环、空队列和播放顺序与旧规则逐例一致 |
| 11 | 播放资源与音频缓存 | `src/playback/resource.rs` | 本地/在线资源 URL 选取和音频缓存 key/失效规则与旧代码一致 |
| 12 | 播放进度 | `src/playback/progress.rs` | 250ms 更新节流、setDuration/setProgress/reset 时间状态语义经显式时间测试通过 |
| 13 | 睡眠定时器 | `src/playback/sleep_timer.rs` | 最短 60 秒、倒计时舍入、歌曲结束和复位规则与旧 store 一致 |
| 14 | 播放器事件状态模型 | `src/playback/engine.rs` | start/stop/seek/error 与竞态事件边界有对照测试；该状态模型不实现真实音频播放、播放器调用链或完整恢复运行时 |
| 15 | 音频效果处理 | `src/playback/effects.rs` | EQ、混响、空间音频、响度均衡、速率真实作用于播放链；按旧配置和处理顺序验收，直通/失败行为与旧 Web Audio 能力边界一致 |
| 16 | 本地扫描目录规则 | `src/local_music/library.rs` | 路径规范化、排序及本地歌曲替换身份与 Electron 入口一致 |
| 17 | 本地音频候选规则 | `src/local_music/scan_rules.rs` | 旧扩展名/隐藏项/文件类型/去重/root folder 归属一致；filesystem runner 另行实现，并发 6 由 #52 验收 |
| 18 | 标签读取/写入 | `src/local_music/metadata.rs` | 支持格式、codec、artist fallback、标签/封面/歌词读取写入及回读与旧 TagLib 行为一致；明确并闭合 Apple freeform/ASF/Xiph/SYLT 差异 |
| 19 | 用户曲库状态 | `src/library.rs` | 收藏云同步变更、最近/历史上限、歌单 CRUD 与身份匹配保持原规则 |
| 20 | 歌单与屏蔽规则 | `src/domain/{dislike_rules,playlist_source}.rs` | 在线歌单转换/刷新、跨源匹配、屏蔽规则解析/匹配/过滤与旧 store 一致；规则纯逻辑已有测试，搜索分页归 #56、搜索历史归 #57，用户曲库状态归 #19，应用状态/调用接线由 #47/#50/#64/#67 负责；不重复写入这些生产模块，也不创建未调用的空壳 |
| 21 | LRC 解析 | `src/lyrics/parse/mod.rs` 中 LRC 边界及对应测试 | 多时间戳、元信息、空行和结束时间与 `parsers.ts` 对照一致 |
| 22 | KRC 解析 | `src/lyrics/parse/mod.rs` 中 KRC 边界及对应测试 | 词级相对时间、语言元数据、翻译/罗马音对齐与旧解析器一致 |
| 23 | QRC 解析 | `src/lyrics/parse/mod.rs` 中 QRC 边界及对应测试 | XML wrapper、词时间、tag、翻译与罗马音窗口与旧解析器一致 |
| 24 | YRC 解析 | `src/lyrics/parse/mod.rs` 中 YRC 边界及对应测试 | 绝对词时间、LRC fallback、翻译/罗马音优先级与旧实现一致 |
| 25 | TTML 解析 | `src/lyrics/ttml.rs` | namespace 属性、agent 对齐、word/background、duration、实体解码/首个非空词时间、坏 XML 对照旧 `ttmlLyrics.ts` |
| 26 | AMLL 转换 | `src/lyrics/amll.rs` | LX/LRC/YRC 选择、重叠裁剪、背景歌词和翻译匹配规则一致 |
| 27 | Mineradio 转换 | `src/lyrics/mineradio.rs` | UTF-16 偏移、空白、行时长及 30% Karaoke 判定一致 |
| 28 | 酷狗在线 API、歌词与评论 | `src/music_api/kugou.rs`, `src/lyrics/providers/kugou.rs` | 参数、签名/响应映射、歌词解密、歌曲评论/热门评论与空/失败分支有旧输入对照 |
| 29 | QQ 在线 API、歌词与评论 | `src/music_api/qq.rs`, `src/lyrics/providers/qq.rs` | QRC 请求、歌词解码、分页、歌曲评论/热门评论和响应映射一致 |
| 30 | 网易云公共 API 与歌词 | `src/music_api/netease.rs`, `src/lyrics/providers/netease.rs` | 无登录前置的网易云搜索/详情/评论/歌词字段、错误和缓存语义一致；认证账号操作由 #33 负责 |
| 31 | 酷我与咪咕 API、歌词与评论 | `src/music_api/{kuwo,migu}.rs`, `src/lyrics/providers/{kuwo,migu}.rs` | 两平台请求、响应映射、歌词格式、歌曲评论/热门评论和失败行为分别对照旧服务 |
| 32 | 平台加密基础 | `src/music_api/crypto.rs` | QQ/QM 等请求签名与黄金输入输出样例一致，不扩展未知协议；#70 负责 provider/module 注册，不写 `crypto.rs` |
| 33 | 网易云认证及登录后 API | `src/netease/**`（不写 `music_api/netease.rs` 或 `lib.rs`） | 登录/注销、二维码/Cookie 登录、签名请求、账号状态与错误恢复；用户歌单/喜欢列表、每日推荐、私人 FM、云端歌曲喜欢/取消喜欢、歌单创建/删除/编辑/公开/歌曲增删、MV 搜索/歌手 MV 列表/MV 详情和播放地址等 API 均可调用；对照真实旧请求/响应 fixture，保持 cookie 和数据契约，并覆盖桌面/Web 编译及目标 HTTP/crypto 能力；依赖 #01 注册 crate module 与 #70 提供跨目标 HTTP contract |
| 34 | 下载队列状态 | `src/download/state.rs` | 排队、运行、完成、取消和失败状态转移及 filename settings 与旧下载 store 一致 |
| 35 | 下载文件输出 | `src/download/files.rs` | 文件名、歌词/封面输出和标签写入调用真实 metadata API，与 Electron IPC 一致 |
| 36 | Native JSON 文档存储 | `src/local_storage.rs` | `.sollin/store` 路径、envelope 归一化、缓存/flush/delete 与旧 Electron 存储一致；提供可由 UI 启动流程调用的 legacy document import API，将 WebView 提取出的旧 localStorage 文档及 localforage 本地音乐文档写入 store；只有完整持久化成功后才记录迁移完成，失败时不丢旧数据且允许下次重试。旧数据的提取与调用时序归 #48 |
| 37 | 备份 DTO | `src/model/backup.rs` | `src/types/backup.ts` 的全部字段、nullable/optional 和 camelCase JSON 往返一致 |
| 38 | 备份选择与兼容归一化 | `src/backup.rs`, `src/backup/normalize.rs` | 默认/空 selection、旧来源别名、未知项、重复项、收藏/歌单同键合并和时间戳优先顺序一致；本单元是 `backup.rs` 唯一写入者，并为 #66 的 `backup::service` 注册模块 |
| 39 | 备份导出 | `src/backup/build.rs` | favorites/playlists/settings/cookie/LX export 字段、时间戳和 summary 与旧数据一致 |
| 40 | 备份恢复规则 | `src/backup/restore.rs`, `tests/backup_restore.rs` | 选择性恢复、歌曲/歌单映射与合并、warnings/counts 与旧策略一致；本单元是 `restore.rs` 唯一生产写入者 |
| 41 | WebDAV 协议 transport | `src/webdav.rs` | URL、认证、PROPFIND、状态错误及既有测试通过 |
| 42 | WebDAV 配置与备份操作 facade | `src/backup/webdav.rs` | 配置读写、WebDAV 转发，以及 build/serialize/upload 与 download/parse 组合；service 测试覆盖 MKCOL/PUT/PROPFIND/GET/DELETE 单文件循环。桌面调用链和在线用户状态/cookie/LX 恢复仍需接入；不把远端循环视为完整应用 E2E |
| 43 | LAN 同步消息契约 | `src/sync/protocol.rs` | host/client wire JSON、消息类型、验证错误和 lx-music 兼容 fixture 一致 |
| 44 | LAN 同步运行时 | `src/sync/runtime.rs` | host/client 生命周期、冲突、重连/取消边界与旧同步服务一致 |
| 45 | LX 来源数据管理与更新提醒队列 | `src/lx_source/mod.rs`, `src/lx_source/library.rs` | 待实现：source add/import/remove/switch、backup state 和提醒偏好读写不变；接收 sandbox runtime 发出的更新提醒，按 source preference 去重并暂存、消费待处理提醒；本单元拥有 LX 子模块注册文件 |
| 46 | LX sandbox bridge | `src/lx_source/bridge.rs` 与其他 bridge 专属文件、`src/ui/components/lx_runtime.rs` | 待实现：单 Dioxus WebView 内 sandbox iframe 对真实 fixture 执行、RPC/error/销毁一致；消费 #45 的来源库契约，#45 负责在 `lx_source/mod.rs` 注册 bridge |
| 47 | 设置/功能状态与持久化 | `src/settings/**` 及 feature store 专属文件 | 现有 `source_switch` 规则不代表完整设置状态和持久化已迁移；迁移 feature store 的 `dislikeRules`、搜索历史及其原持久化字段/default；设置中可编辑屏蔽规则，恢复后状态不丢失；其余设置键、默认值与独立持久化约定保持一致 |
| 48 | Dioxus 应用壳/导航与 UI 模块注册 | `src/ui/app.rs`, `src/ui/legacy_storage.rs`, `src/ui/mod.rs`, `src/ui/components/mod.rs`, `src/ui/components/player/mod.rs`, `src/ui/components/settings/mod.rs` 及其他 UI 父模块 registry files | 路由、Outlet、导航和启动 contract 与旧 21 个 route 一致；唯一拥有 UI 父模块注册文件，为页面/播放器/设置等 UI feature components 注册子模块。Native 启动时在任何 store hydration 前，从实际 WebView origin 提取 legacy localStorage 与 localforage/IndexedDB 本地音乐文档并调用 #36 import API；提取或写入失败时保留源数据、报告具体失败且不得继续伪装迁移已完成。启动时初始化 #45/#46 LX runtime，并接入 #45 的待处理更新提醒消费；Web localStorage key 迁移仍归 #68，不访问 localforage |
| 49 | 共享列表/搜索/封面组件 | `src/ui/components/shared/**` | 待实现：实际页面调用中的 song/actions/navigation、空态和交互与旧组件一致 |
| 50 | 业务页面、播放器、设置入口、本地音乐入口、评论与业务弹窗 UI | `src/ui/pages/**`, `src/ui/components/player/**`（不含 `audio_element.rs`）, `src/ui/components/lyrics/**`, `src/ui/components/comments.rs`, `src/ui/components/mv_player.rs`, `src/ui/modals/**`（不含 `settings/backup.rs`, `updates.rs`, `announcements.rs`） | 待实现：页面、播放器、歌词、评论交互逐路由对照旧 UI；接入稳定的真实播放、搜索/API、存储、同步和下载 services；歌曲菜单可添加屏蔽规则，搜索结果过滤已屏蔽歌曲；本地音乐页面通过 #51 的目录选择能力完成选择/取消、合并去重、重扫、空结果/无权限提示，并接入 #52 scanner、#62 state、标签编辑和播放；网易云登录 QR/Cookie、歌单新建/导入、本地标签编辑等 modal 有实际入口；NeteaseHome/ArtistDetail 的 MV 搜索与播放 modal 覆盖成功、空结果、失败、关闭；SourceSwitchPopover 覆盖候选选择/拒绝并调用 #64；设置 modal 的入口、导航及主题、窗口、快捷键、缓存、同步、诊断等既有通用设置均可用，并消费 #47/#51/#67/#73/#74 的相应契约；消费 #45 的待处理 LX 更新提醒并按旧行为显示/关闭提醒；列表分页、五平台评论/热门评论分页与所有 loading/empty/error 状态有明确验收；播放器组件消费 #64 的稳定 runtime contract；#48 负责注册 UI module |
| 51 | Desktop/Web 系统能力与总集成 | `src/desktop/**`, `src/main.rs`, `src/ui/media_session.rs`, 独立 Rust build workflow | 单一 native event loop；提供目录选择/取消结果、窗口/托盘/快捷键/媒体控制及平台行为、Desktop/Web 构建和全功能清单有可复现验收；`src/main.rs` 是本单元唯一启动入口写入者，不写 `Cargo.toml`、`lib.rs`、playback registry 或 coverage workflow/script。依赖/模块注册由 #01 唯一落地，本单元按需提供经确认的依赖/模块请求 |
| 52 | 本地 filesystem scan runner 实现 | `src/local_music/scan.rs` | 独占该文件的实现写入；实际目录遍历、并发 6、不可访问目录处理、时间戳、metadata reader 调用与 Electron `scanLocalMusicFolders` 结果对照；依赖 #17/#18 |
| 53 | LAN 同步共享 DTO | `src/model/data_sync.rs` | 对照 renderer/main 两处 wire types，覆盖 nested snapshot 与未知用户数据 JSON；不要未经决策合并前端 9527 与 Electron 23332 默认端口 |
| 54 | LAN 收藏冲突合并规则 | `src/sync/merge.rs` | 本地顺序、远端新增、add/remove 冲突优先级、确认记录剪枝与 `dataSyncState.ts` 一致；真实 JSON fixture 覆盖 id/platform identity |
| 55 | 备份偏好与 LX source 输入归一化 | `src/backup/entries.rs` | bool/int/double/stringList coercion、未知类型、必需 LX 字段、rawScript/alert defaults 和时间 fallback 对照旧策略 |
| 56 | 搜索分页规则 | `src/domain/search.rs` 中独立分页规则 | positive allPage 优先，其次 positive total，最后按 count/limit 的 hasMore 行为与 `officialSearchApi.ts` 一致；边界测试不改既有交错规则 |
| 57 | 搜索历史状态 | `src/domain/search_history.rs` | trim/空白折叠、case-sensitive 去重前置、20 条历史上限、remove normalize 和 clear 与 featureStore 一致 |
| 58 | 备份 summary 与 selection 读取 | `src/backup/summary.rs` | 默认/显式空 includedItems、缺失 summary 算法、entry count、fallback 平台优先级对照 TS |
| 59 | LAN snapshot 默认与等价比较 | `src/sync/snapshot.rs` | default/empty snapshots 与双写源一致；clone 和稳定比较对对象键序无关、对数组顺序敏感 |
| 60 | 备份 JSON envelope parsing | `src/backup/parse.rs` | nested/legacy flat input、schema defaults、own-property三态、原始列表提取去重和字段归一化与旧 `parseWebDavBackupData` 一致 |
| 61 | 本地 scanner parity 验收 | 只读验收 #52 的 `src/local_music/scan.rs` 与旧实现/测试，不新增该文件写入负责人 | 核对跨根目录深度优先枚举、隐藏/非音频排除、失效根/不可读目录行为及首次 rootFolder 归属；不得与 #52 重复写入同一文件 |
| 62 | 本地音乐 store 状态 | `src/local_music/state.rs` | folders/song/scanError/time/tagPriority 转移和 replace-song identity/url preference 一致 |
| 63 | 备份 restore song/list mapping parity | `tests/backup_restore_parity.rs`（新增测试；不写 `restore.rs`） | 用真实 TS 策略输入覆盖歌曲/歌单构造、fallback platform、排序与字段合并；由 #40 保持生产源码唯一写入权 |
| 64 | 真实播放 runtime、换源、效果与资源编排 | `src/playback/runtime.rs`, `src/ui/components/player/audio_element.rs` | 接通音频元素与 `PlaybackEngineState`/队列/进度；消费 #15 的 EQ/混响/空间/响度/速率效果接口并使设置实际作用于播放链；依赖 #01 的 playback registry、#20 屏蔽规则、#47 feature store、#46 LX bridge 与 #74 音频缓存 API；从播放队列跳过符合 `dislikeRules` 的歌曲，边界测试覆盖连续屏蔽/空队列/无下一首；在线播放按 `SourceSwitchSettings` 的 origin→findMusic→LX scripts 阶段及平台/脚本顺序解析，消费 #73 的 URL cache；维护粘性替代源和用户拒绝选择，失败重试时失效对应 quality URL cache，不混同 #74 音频字节缓存；#50 的 SourceSwitchPopover 消费稳定候选/确认接口。播放、暂停、seek、事件、过期请求、超时、恢复、切歌和全队列失败均有可复现测试/平台验收；本地播放失败时 macOS `afconvert` 重试、其他桌面平台返回“不支持本地音频转码兜底”错误与旧行为一致；Web/Desktop 分别验收 |
| 65 | 下载传输与任务执行 service | `src/download/{mod.rs,transport.rs,service.rs}` | 在线/本地输入写临时文件，报告进度、响应取消、清理失败临时文件并调用 #35 finalizer；测试本地 HTTP fixture 下成功、断网、写入失败、取消与元数据警告，保留旧事件/任务状态语义；本单元唯一拥有 download 子模块 registry |
| 66 | 备份应用导入/导出与恢复接线 | `src/backup/service.rs`, `src/ui/components/settings/backup.rs` | 收集真实 user/auth/LX state 构建 schema v1；离线 JSON 与 WebDAV 上传/下载、legacy/current parse、用户确认和选择性应用恢复接通；用户收藏/歌单、cookie、LX 分别由真实 service 应用并维持已声明不恢复 local favorites/local playlists/settings 的合同；错误不产生半应用状态 |
| 67 | LAN 快照应用编排与兼容接线 | `src/sync/{mod.rs,service.rs}`, `src/ui/components/settings/sync.rs` | hydration 后启动、订阅变更/延时推送、revision/source 去回环、冲突合并/应用、信任设备和设置 UI 接通 #44；feature 快照含 `dislikeRules` 且两端应用后行为一致；兼容 `electron/dataSyncLxCompat.ts` 的 lx-music host/client fixture；不传文件/cookie/播放 URL；本单元唯一拥有 sync 子模块 registry |
| 68 | Web storage adapter 与旧 localStorage 数据迁移 | `src/local_storage_web.rs`, `tests/local_storage_web.rs` | Web 端只使用浏览器 localStorage 持久化后端；既有 localStorage/Zustand envelope 及 localStorage key rename/legacy payload 从真实 fixtures 读写一致，迁移幂等且失败保留旧数据；不迁移 localforage，Electron native `~/.sollin/store` 和 localforage 一次性导入归 #36 |
| 69 | 更新、公告、在线歌单自动刷新与本地 analytics | `src/services/mod.rs`, `src/services/{updates,announcements,analytics,online_playlists}.rs`, `src/ui/modals/{updates,announcements}.rs` | 作为 services 子模块唯一注册 owner，在 #01 注册 `services` crate module；接通 Release 检查、公告 fingerprint 已读、12 小时周期在线歌单刷新（调用 #28–31 对应详情 API，按 #19 状态更新 `lastSyncedAt/lastSyncError`）及本地 analytics；启动失败不阻塞，手动检查行为保留；只记录旧版真实调用的本地统计，不新增远端上报。#48 负责 startup 生命周期触发这些 services |
| 70 | Browser/WASM HTTP provider boundary | `src/music_api/http.rs`, `src/music_api/mod.rs`, `src/lyrics/mod.rs`, `src/lyrics/providers/mod.rs` | 既有 HTTP request contract 在 WASM/Web 可构建且实际走浏览器网络；在线歌词 provider 模块在 Web 有真实 caller/导出，不再因 native-only module gate 被整体排除；native path 不回归，provider 能在允许目标调用；区分浏览器 CORS/平台端点阻断与 Rust 解析/映射错误。模块内容归本单元，crate root `lib.rs` 注册归 #01 |
| 71 | 音频输出设备管理 | `src/playback/output_device.rs`, `src/ui/components/settings/audio.rs` | 按 WebView/Web 支持范围枚举/选择输出设备、呈现测试音/切换结果；不支持、权限拒绝或设备消失时明确失败并保留/恢复播放状态，不伪报成功；#01 负责 `playback/mod.rs` 注册 |
| 72 | Rust 四维 coverage enforcement | 独立 `rust-coverage` script/workflow、coverage config；不写 #51 的 Rust build workflow，也不改 `.coverage-thresholds.json` 门槛 | 先证明工具对 Rust lines/branches/functions/statements 的真实语义，再依据阈值 JSON 实现可运行阻断命令；使用故意未覆盖 fixture 验证低于任一门槛会失败。不得把 LLVM regions 冒充 statements；若无法按原合同测量，报告阻塞的 exact metric 和要求用户决策，不静默更改阈值 |
| 73 | API 数据缓存运行时与设置 | `src/cache_service.rs`, `src/ui/components/settings/cache.rs` | 复用 `src/cache.rs` 规则接入实际 get/set/remove/cleanup/clear 和 API consumers；#28–31 在各自 provider 文件中消费缓存服务，#50 消费设置 UI；保持旧 key、TTL、容量淘汰语义；设置页能读取/修改缓存设置、显示统计并清理；验证缓存命中/过期/失效失败分支；#01 负责根模块注册 |
| 74 | 音频缓存 runtime 与设置 | `src/audio_cache.rs`, `src/ui/components/settings/audio_cache.rs`；不写 `playback/runtime.rs` | 提供稳定 API，复现 `src/services/audioCache.ts` 的 IndexedDB/桌面 WebView 可用范围、缓存 key/过期/容量清理/统计；设置页可禁用、查看与清理。由 #64 消费 API 并将真实播放资源读写接入缓存；容量/配额/读写错误不误报命中，Web 与 Desktop 对照验收；#01 负责根模块注册 |

## 波次与冲突控制

1. 每个有代码写入的工作单元只接受一个写入负责人；其它单元可承担只读验收，但不得共同改同一目标文件。共享契约先由其生产者稳定，再由实际消费者接入。
2. 同一工作单元按“读旧实现/调用者 → 写失败测试 → 实现 → 定向验证 → 主代理检查 diff 与契约”完整交付；阶段验收以实际变更和结果为准，不以代理结论为准。
3. #12 播放进度（4 项）、#17 本地扫描候选规则（4 项）、#25 TTML 解析（当前 5 个测试）、#34 下载状态（8 项）、#37 备份 DTO（3 项）、#38 备份归一化（6 项）、#47 Source Switch 规则（6 项）、#53 LAN DTO（3 项）、#54 收藏冲突合并（6 项）、#55 备份偏好/LX entry 归一化（4 项）、#56 搜索分页（3 项）、#57 搜索历史（4 项）、#58 备份 summary/selection（6 项）、#59 LAN snapshot/equality（4 项）已交付或集成。#60 parser 常规输入有定向对照，超大 schemaVersion 有 JS Number/Rust i64 边界差异。#52 实现存在但串行扫描尚未等价旧并发 6；#61 是只读验收，包含不可读目录跨平台 evidence。#30 只有网易云歌词 provider/EAPI 子集。#39–42 是 DTO/规则/协议/service 能力，不代表应用级备份恢复；#44 是 native runtime，不代表 LAN store/UI 流程。新增 #64–74 明确负责之前没有生产 owner 的真实播放、下载 transport、应用状态恢复、LAN 应用编排、Web storage/HTTP、更新公告/analytics、输出设备、API/音频缓存 runtime 和四维 coverage contract。#40 是 `restore.rs` 唯一写入者，#63 只拥有独立 parity tests。当前完整 offline cargo tests、fmt、Desktop Clippy 和 Web/WASM check 的证据见 `docs/RUST-REFACTOR-STATUS.md`，最终覆盖和产品级流程仍需新增工作单元验收。
4. 页面与 service 不在契约稳定前并行猜接口；#51 不删除旧 TypeScript/Electron 入口，直到所有相关行的验收完成且旧功能清单无未覆盖项。
5. 最终总集成对照 `docs/功能流程文档.md`、README、真实旧代码和数据样例；`.coverage-thresholds.json` 四维 100% 门槛及 Windows/macOS 专属行为属于独立验收，不以 Linux 编译替代。
6. 新增集成单元的依赖为：#01 独占 Cargo、crate root 与 playback registry，模块生产者提交注册请求；#48 独占 UI 父注册 files，消费页面/组件模块；#36 提供 native store migration API，#48 在 store hydration 前通过实际 WebView 提取 legacy localStorage/localforage 数据并调用；#38 注册 backup service，#45 注册 LX bridge，#65 注册 download service，#67 注册 sync service，#69 注册 services 子模块；#70 注册 music API/lyrics providers。#33 依赖 #01/#70；#28–31 依赖 #70 的 browser/native HTTP 和 provider registry，#29/#31 依赖 #32 签名基础；#28–31 provider 消费 #73 缓存 API；#64 依赖 #01、#11/#14、#15、#20/#47 屏蔽规则与状态、#46/#70 的 provider/LX contract、#73 URL cache、#74 音频缓存 API 和 #48 的 runtime host；#50 消费 #64 稳定 runtime contract，不构成 #64 的前置依赖；#15 先提供可消费的效果 contract，再由 #64 接入播放链；#15/#71 依赖 #64 仅表示真实设备/播放验收，不反向阻塞 runtime contract；#65 依赖 #34/#35/#70 和稳定 URL/HTTP 输入；#66 依赖 #38/#39/#40/#42/#45/#47/#48/#68；#67 依赖 #43/#44/#47/#48/#54/#59；#68 使用独立 Web localStorage adapter，Electron 的 localforage 迁移归 #36 提供存储 API、#48 执行启动提取；#69 依赖 #19/#28–31/#47/#48，由 #48 接入 startup 生命周期；#73 依赖 #01/#47/#48，由 #28–31 provider 和 #64 消费；#74 依赖 #01/#47/#48，由 #64 消费。#50 依赖 #48 和稳定 service/API，不拥有这些 service 的生产文件。#51 依赖 #01/#48 及全部业务模块，完成最终编译/平台集成且不写注册文件。#72 在最终总集成前独立证明覆盖工具和四维门槛语义。
7. 用户数据或对外契约不能因迁移重定义；尤其 `~/.sollin/store` 与 Web `localStorage/localforage` 属于两条不同持久化路径，LAN 端口默认值和 wire JSON、WebDAV schema/cookie/LX 恢复选择保持旧合同。在线 API 或平台 CORS 的真实外部失败只阻塞对应 provider/目标，不用 mock 结果替代，也不阻塞独立 UI/本地功能工作。
8. #72 若发现标准工具不能可信测量 Rust statements，继续查证能否用语义匹配原合同的测量方式；若没有，不得把 regions/lines 冒充 statements 或改写阈值，须明确阻塞四维 coverage 最终门禁并向用户请求唯一影响验收契约的决定，其他模块继续推进。
9. 实施过程中如果发现工作单元验收标准与 `docs/功能流程文档.md` 真实代码相冲突，先核对实际调用与旧输出，再修正具体合同并记录其证据；不得把旧文档中的过时表述当作旧版现存行为。
