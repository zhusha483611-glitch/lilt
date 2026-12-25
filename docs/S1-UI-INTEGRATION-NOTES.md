# S1-B02b `ui/app.rs` 接线交接

> 本文是 `ui-integrator` 的接线设计和依赖清单。当前只审阅了 producer contracts，**尚未修改 `src/ui/app.rs`，也未运行 Cargo**。`ui/app.rs` 仍是唯一写入 owner；producer 完成并确认以下接口后再实现。

## 先固定边界

`App` 只负责四件事：按平台建立持久化边界、在渲染前完成 hydration、注入同一份 `AppState`/`UiServices`、启动非阻塞的横向服务并注册唯一写回 effect。它不重新实现 JSON 解析、缓存策略、同步冲突规则、在线歌单 fetcher 或页面业务。

接口 producer → consumer：

| Producer | 当前可消费的接口 | `App` 的用途 | 仍缺的输入 |
| --- | --- | --- | --- |
| `app-runtime` | `hydrate_from(&mut dyn DocumentSource) -> HydratedAppState`、`NativeDocumentSource::at_root`、`import_legacy_extraction`、wasm `WebDocumentSource::browser` | hydration 前导入（native），再构造 `AppState` | Native 仍没有实际 `LegacyStorageReader`/WebView profile bridge；Web source 没有公开 write sink |
| `storage-runtime` | `JsonDocumentStore::{write_typed,flush_document,flush,transaction}`、`StorageTransaction::{stage_write[_typed],stage_delete,commit,rollback}` | 统一 typed 文档写回和迁移提交 | App 需要保存 store handle；Web 的同形 write/flush facade 尚未出现 |
| `cache-runtime` | `CacheRuntime::{from_documents,native,web,clear_all}`；`AudioCache::{native,web}` | 从 `cache-settings`、`audio-cache-settings` 初始化 API/audio cache | `UiServices` 还只有 `from_documents`，未暴露 `CacheRuntime`/audio handle，需先冻结注入形式 |
| `startup-services` | `StartupAnalytics::load_started`；`collect_startup_network_results`/`run_startup_network_checks`；`OnlinePlaylistRefresh` trait | hydration 后启动统计和独立网络检查；在线歌单只注册 trait caller | 具体 playlist fetcher 由 S3-05 提供；dismissed announcement 的读写 sink 尚未接入 |
| `sync-runtime` | `DataSyncService<S>`、native `DataSyncRuntime::{host,client}`、`RuntimeHandle.events` | native-only 启动 host/client、接收快照、延迟 push | 没有 App 生命周期 facade（配置/事件轮询/400ms push/writeback）；Web 只应报告 unavailable |

## 唯一启动顺序

下面顺序必须保持；不要在 `Router` 或页面首次渲染后才 hydrate，也不要在 render 中 await 网络请求。

1. **解析平台存储根**。Desktop 使用 `<home>/.lilt`（`sollin_home` + `NativeDocumentSource::at_root`）；Web 使用 `WebDocumentSource::browser()`，无浏览器 storage 时使用显式内存 fallback 并保留能力错误。缓存 audio 文件目录必须和 storage root 分开传入 `CacheRuntime::native`。
2. **一次性 legacy 预读取（native only）**。若 migration marker 未完成且 host 提供 `LegacyStorageReader`，调用 `LegacyStorageExtractor::extract`。只在 `retry_marker.retry_required == false` 时调用 `NativeDocumentSource::import_legacy_extraction`；导入失败保留 marker 未完成并把具体错误加入启动诊断，不能删旧 WebView 数据。没有 profile/bridge 时跳过导入并记录外部 blocker，不伪造成功。
3. **Hydration**。将 source 交给 `hydrate_from`，保留 `HydratedAppState::documents`（17 个文档）和 `document_errors`。单文档坏 JSON/I/O 只替换该文档默认值，不阻塞其他 store。
4. **构造运行时服务**。从 hydrated documents 读取 `cache-settings`、`audio-cache-settings`；native 用 `CacheRuntime::native`，Web 用 `CacheRuntime::web`，无存储时使用 `from_documents`。从 `download` typed state 构造下载服务。此步只构造，不写回。
5. **注入上下文**。一次性调用 `provide_app_state_with(hydrated)` 和 storage-aware `provide_ui_services(...)`。`AppState` 需要以 hydrated 值初始化；页面缺 provider 时的默认 fallback 只保留给孤立页面测试，不能由 shell 使用。
6. **启动本地统计**。对同一 analytics document 建立 `StartupAnalytics::load_started`；启动计数先持久化，再启动其它网络任务。所有事件仍写本地 storage，不新增服务端上报。
7. **并行启动网络检查**。在 `use_future`/等价的 app-owned task 中调用 `collect_startup_network_results`（或 `run_startup_network_checks`）。update/announcement 各自得到 `StartupCheck`；错误进入 notice/diagnostic，不得阻塞 Router。announcement 使用 hydrated 的 dismissed fingerprint；最多 10 页由 producer 保证。
8. **启动在线歌单刷新**。只在 S3-05 concrete fetcher 已注入后调用 `OnlinePlaylistRefresh`/S4 application caller；刷新成功或失败都回写 library，失败保留旧 `lastSyncedAt`。S1 只保留 trait，不在 App 临时实现 provider。
9. **启动 LAN（Desktop only）**。读取 sync config，按 mode 构造 `HostConfig` 或 `ClientConfig`，把 initial snapshot 由 hydrated local state 构造后启动 `DataSyncRuntime`。由一个 task 消费 `RuntimeEvent::Snapshot/Error/Connected/Disconnected`；接收快照后调用 `DataSyncService::receive_snapshot`，`Applied` 才更新 AppState 并调度写回。任何 local mutation 走单一 400ms debounce 后 `push_snapshot`，禁止 remote apply 反向广播循环。Web 不构造 runtime，状态明确为 unavailable。
10. **注册唯一写回 effect**。对 state、cache settings、download service、source-switch 等 dirty changes 做 debounce/批量 transaction。写入成功才清除 dirty；失败保留上一份成功文档和 pending retry，不把内存状态显示为 durable。App teardown/close 仅 best-effort `flush`，不替代正常写回。

## 写回文档映射

Native 交易应使用一个 `JsonDocumentStore::transaction()`，在同一 commit 中 stage 以下文档；不要直接散落 `write_immediate`：

- `ui`: `AppState.ui.to_persisted()`
- `feature`: `AppState.feature.to_persisted()`
- `source-switch`: `AppState.source_switch.to_persisted()`
- `download`: `AppState.download.to_document()`
- `auth`: `AppState.auth.to_document()`
- `player`: `AppState.player.to_persisted().to_document()`
- `user`: `AppState.library.to_document()`
- `local-music`: `AppState.local_music.to_document()`
- `lx-source-config`: `AppState.lx_library.to_persisted()`（producer 的 envelope 规则保持不变）
- `cache-settings`: `UiServices` 中 API cache 的 `to_document()`
- `audio-cache-settings`: `UiServices` 中 audio cache 的 `to_document()`

`window-state`、`global-shortcuts`、`toggle-source`、`webdav`、`misc`、`analytics` 暂无对应 `AppState` typed field；写回时保留 hydrated raw document，除非各自 producer 提供明确 mutation facade。`analytics` 由 `StartupAnalytics` 自己立即写入，不得被 App state transaction 覆盖。启动统计的真实 key 是 `sollin-analytics`，不是 hydration 列表中的 `analytics`；App 不能把这两个名字默认为同一文档。

legacy migration marker 不是普通 UI 写回：只有 extractor 成功且所有 legacy documents 通过 storage transaction/commit 后才标记完成；任何失败都保留旧数据和可重试状态。

## 需要 producer 裁定的命名冲突

- `HYDRATED_DOCUMENTS`/`PERSISTED_DOCUMENT_NAMES` 目前列 `webdav`、`analytics`，但服务边界常量是 `webdav-config`、`sollin-analytics`。`NativeDocumentSource::import_legacy_extraction` 只把旧 `webdav` 映射到 `webdav-config`；常规 hydration 仍按 `webdav` 读取。App 写回必须等 storage/runtime 统一 canonical name，不能在 App 里同时写两份。
- `StartupAnalytics` 通过 `ANALYTICS_STORAGE_KEY = "sollin-analytics"` 直接读写；hydrated raw `analytics` 不是可替代输入。启动统计应拥有自己的 keyed store adapter，且 App state transaction 不得覆盖它。
- Web legacy key 表没有 analytics/webdav-config；Web sink 需要明确非-Zustand document 的 key（旧 `readAppDoc` 规则）和迁移/删除语义。

## 确定性测试 / fixture 设计（实现后再运行）

测试只验证 bootstrap contract，不把网络或系统窗口放进 App 单测。建议在 `tests/ui_app_integration.rs`（或 app.rs `#[cfg(test)]` 的纯 helper）覆盖：

1. **Desktop hydration fixture**：用 `tests/fixtures/legacy_storage/partial.json` + temp `.sollin/store`，断言 `ui/feature/local-music` 恢复、cache settings 注入、`document_errors` 为空；同一输入重启得到相同 `AppState`。
2. **Malformed/failed read fixture**：写入损坏 `ui.json`、有效 `feature.json`，断言只有 `ui:<error>` 进入 `document_errors`，feature 仍可用；禁止 `.ok().flatten()` 把坏文档伪装成缺失。
3. **Legacy retry fixture**：`corrupt.json` 与 reader error 混合；断言 extractor 返回有效文档 + `retry_required`，store 不写 migration marker；修复 reader 后重试，所有文档 commit 后 marker 才出现。
4. **Web migration fixture**：`MemoryKeyValueStorage` 只提供旧 localStorage key，断言 hydration 读到 Zustand envelope、成功迁移删除旧 key；写失败时旧 key 保留且 `document_errors` 有错误。Web fallback 不启动 native sync。
5. **Writeback round-trip**：变更 theme、feature history、queue、library、download 后单 transaction commit，重新 hydration 与原值一致；用阻塞 `store/<doc>.json` 验证 commit 失败后旧文件不变、pending 可 retry。
6. **Cache runtime injection**：固定 `cache-settings`/`audio-cache-settings` 文档，断言 `CacheRuntime` 的 enabled/max size 与文档一致；写一个 API hit 和 audio record，重建 runtime 后只在对应 persistent adapter 可读，禁用时不写入。
7. **Startup isolation**：给 update/announcement futures 一个成功、一个失败，断言 `StartupNetworkResults` 同时保留两种结果；`StartupAnalytics::load_started` 使 launch counter +1 且文档写回。
8. **Sync loop prevention**（native contract test）：same source、unchanged、stale revision 均不改 AppState；`Applied` 快照才写回并触发一次 debounced push；Web capability reports unavailable。

测试必须依赖 deterministic memory/temp adapters，不改真实用户目录、不访问 GitHub/LAN、不启动 Dioxus renderer；执行结果在 S1 ledger 记录，未运行前不能写“通过”。

## 当前 blocker / resume 条件

- **Native legacy bridge**：`LegacyStorageReader` contract 已存在，但没有真实 WebView profile/export provider。由 host/build owner 提供 profile 或一次性 export artifact 后，App 才能接入 B01a。
- **Web write sink**：`WebDocumentSource` 目前是只读 reader，`WebStorage` 私有在 source 内；B02b 需要 storage-runtime 提供可写同形 facade，再由 App 注入，不能复制 localStorage 逻辑。
- **UiServices cache injection**：`CacheRuntime` 已有构造函数，但 `UiServices` 尚未暴露 API/audio cache handles；先冻结 `UiServices::from_runtime`（或等价稳定方法）再写 App。
- **Sync lifecycle facade**：`DataSyncService` 与 `RuntimeHandle` 是底层 contract，缺少由 App 统一持有/取消/400ms debounce/写回的 facade；sync-runtime 需补齐后再接线。
- **Online playlist caller**：S1 只有 `OnlinePlaylistRefresh` trait；具体 S3-05 fetcher 与 S4-02 caller 未就绪时，App 只能注册 contract，不能临时网络请求。
- **Cross-platform app root**：`sollin_home` 只拼接传入 home，App 还没有统一的 native home resolver（HOME/USERPROFILE/测试 override）；实现前需由 build/host owner 固定路径来源。
