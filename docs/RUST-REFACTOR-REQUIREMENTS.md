# Rust 重构未完成任务需求与分阶段实施计划

**状态：** 待执行需求清单（不是完成声明）  
**基线：** 应用 `1.3.8`；行为以 [`功能流程文档.md`](./功能流程文档.md) 和现有 TypeScript/Electron 实现为准。  
**目标：** 用 Rust + Dioxus Desktop/Web 接替 React + Electron 的生产路径，保留现有功能、持久化字段、备份格式、同步协议和平台边界。

## 1. 完成定义

本重构只有同时满足以下条件才算完成：

1. Rust/Dioxus 启动路径实际完成 hydration、服务初始化、页面渲染和状态写回；Electron/React 不再是生产入口。
2. `功能流程文档.md` 第 1–12 节的主流程、异常分支和 Desktop/Web 边界均有 Rust 调用链。
3. `~/.sollin/store`、Web `localStorage`、备份 JSON、WebDAV 和 LAN wire JSON 与旧格式兼容，真实旧数据可读写往返。
4. 播放、在线服务、网易云登录、本地文件/标签、歌词/评论、下载、备份/同步、设置和桌面系统控制均有自动测试或明确的端到端/平台验收证据。
5. Linux Desktop 与 WASM/Web 构建通过；Windows/macOS 专属行为在对应平台验证，不能用 Linux 编译替代。
6. `.coverage-thresholds.json` 的 lines、branches、functions、statements 四项 100% 门槛有真实可运行的阻断命令。不能把 LLVM regions 冒充 statements。
7. 只有完成上述证据后，才删除 TypeScript/Electron 生产实现和失效依赖。

## 2. 磁盘清理记录

- 已删除 `target/`，清理前约占 **20G**。
- 删除后仓库内没有剩余 `target` 目录；源码、`Cargo.toml`、`Cargo.lock`、测试和文档均保留。
- 清理后磁盘约剩 **29G** 可用空间（37% 已用）。
- 清理前最后一次验证记录为：`cargo test --offline` 共 **542 项通过**，`cargo fmt --check`、Desktop Clippy 和 WASM `cargo check` 通过。清理后暂不重新编译，避免立即重新生成大型产物；S1–S6 完成后再统一重建并记录最终结果。

## 3. 当前判断

### 3.1 已具备、但主要停留在模块级的能力

- 共享 DTO、JSON camelCase、歌曲身份、队列规则、屏蔽规则、搜索交错和多数持久化规则。
- LRC/KRC/QRC/YRC/TTML 解析、AMLL/Mineradio 转换和五平台部分歌词 provider。
- 播放器纯状态、换源候选排序、失败恢复模型、效果参数、睡眠计时器和输出设备错误模型。
- 本地扫描规则、Lofty 标签读写、外置歌词/封面、ReplayGain、下载文件 finalizer。
- 备份 schema/归一化/恢复规则、WebDAV 协议、LAN snapshot/merge/runtime。
- LX 源库、沙箱 iframe/RPC 状态机、更新提醒队列。
- Dioxus 路由壳、基础 AppState、少量列表和页面状态组件。

这些实现有大量 Rust 单元/集成测试，但没有自动变成产品功能。当前真正阻断点是 **App 没有组装服务，页面没有调用业务服务，播放器没有音频宿主，Rust 也没有接替 Electron 的生产入口**。

### 3.2 状态标记

| 标记 | 含义 |
| --- | --- |
| **模块完成** | 规则/DTO/服务已有实现和定向测试，但不代表产品链路完成。 |
| **部分接入** | 有服务或控制器，缺少实际调用方、持久化写回或宿主能力。 |
| **未完成** | 缺少生产实现、页面入口或关键协议。 |
| **阻断** | 存在会使验收无法进行的关键缺口；必须先解决或记录真实外部依赖。 |
| **外部验证** | 代码可准备，但需要 Windows/macOS、真实 WebView、媒体设备或平台服务。 |

### 3.3 证据等级

状态和证据必须分开记录，不能把模块代码误写成产品可用：

| 等级 | 证据含义 |
| --- | --- |
| **L0** | 没有 Rust 生产实现或没有稳定调用者。 |
| **L1** | Rust 类型/规则/服务代码存在。 |
| **L2** | Rust 单元测试或确定性 fixture 通过。 |
| **L3** | 跨模块集成、持久化回环或本地协议 fixture 通过。 |
| **L4** | 真实 Dioxus/WebView、音频、文件系统或目标平台端到端通过。 |
| **L5** | 全量回归、覆盖门禁、发布构建和旧入口退役证据齐全。 |

当前多数“模块完成”任务只有 L1–L2；S1–S5 的退出条件是逐项推进到 L3/L4，S6 完成代码冻结后，最终全量门禁才可达到 L5。

## 4. 阶段总览与依赖

```text
 S1 契约、App 启动、存储与横向服务
  ↓
 ┌────────────────┬────────────────┬────────────────┐
 ↓                ↓                ↓
 S2 播放/LX/音频  S3 在线 API/认证  S4 本地/下载/数据  （可并行）
 └────────────────┴────────────────┴────────────────┘
                         ↓
 S5 Dioxus 页面、歌词评论、设置和桌面交互
                         ↓
 S6 集成收口、质量审查与发布准备
                         ↓
 最终一次全量编译/测试/平台验收
```

S2、S3、S4 只能在 S1 稳定的 `AppState`、存储和服务注入契约上并行；并行仅适用于各自的 producer、规则修复和确定性 fixture。S2-02 的 provider 部分必须等待 S3-01 的 URL contract、LX 部分等待 S2-04 的 bridge facade；S3-02/S3-04/S3-05 的 provider caller 必须等待 S3-01，S3-03 先消费 `platform-providers` 的 HTTP boundary，S3-04 还必须等待 S3-03 auth facade；S4-01 的本地播放入口等待 S2-02/S2-01，S4-02 的在线刷新等待 S1-B05 → S3-05 的 trait/实现链，S4-03 的 URL/歌词/封面解析等待 S3-01/S2-02，S4-04 的 store 写回等待 S1-B02a/B02b、LX/auth 恢复路径等待 S2-04/S3-03。消费者不得在契约稳定前猜接口。每个阶段内部按文件所有权并行，不允许多个代理同时写同一注册文件。`src/ui/app.rs`、crate 根模块注册和最终 Cargo/CI 文件各自只有一个 owner。

现有 `RUST-REFACTOR-WORK-UNITS.md` 的 29 个粗粒度单元和 `RUST-REFACTOR-63-AGENT-PLAN.md` 的 74 个细粒度单元继续作为文件边界参考；本文件的 S1–S6 是六个可执行阶段，不把“74 项”当作已启动或已完成的数量。旧单元跨越多个阶段时，按**独立交付物**拆分，不让同一个完整单元同时归属多个阶段：#66 的 backup protocol/service facade 交付物唯一归 S4（S4-04），BackupModal/Settings 应用交付物归 S5（S5-07）；#67 的 sync protocol/runtime/service 交付物唯一归 S1（S1-B06），hydration/lifecycle 写回仍归 S1（S1-B02b），sync UI 归 S5（S5-07）；#72 的工具研究与 fixture 设计唯一归 S1（S1-A01），coverage runner 与最终门禁唯一归 S6（S6-03）；#29 仅归 S6 做总集成和旧栈退役。新阶段 ID（S1-A/B、S2…）才是唯一执行/验收账本，旧 # 编号只表示参考文件边界。

## 5. 分阶段需求与任务分配

### S1：工程契约、App 启动与横向服务

#### S1-A：工程门禁与共享契约

**阶段目标：** 固定公共 DTO/持久化/构建契约，准备可重复的低磁盘测试门禁。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S1-A01 | **Rust coverage 指标/fixture 设计：未完成/阻断**。研究并固定 lines、branches、functions、statements 的可信语义，设计故意未覆盖 fixture 和 runner 输入输出 contract；本任务不实现最终 runner。 | 当前没有 runner；标准工具没有可直接等价的 Rust statements 指标。 | `quality-coverage` | fixture 规格必须能让 S6-03 验证任一维低于 100% 会失败；若无法可信测量，形成 exact metric/blocker 报告，不改阈值。 |
| S1-A02 | **构建/打包切换：未完成**。Rust Desktop/Web 的可复现入口、发布资产和 CI；明确 Rust binary 如何替代 Electron BrowserWindow，并把 `electron/main.ts` 降为最终门禁通过前的回滚入口；本任务是 CI/entry 文件唯一 owner。 | `electron/main.ts` 仍加载 React `dist`，package files 不含 Rust binary。 | `build-release` | 产出并固定 `scripts/build-rust-release.sh --offline`：脚本只复用最终门禁已生成的 `target/release/lilt` 与 WASM/静态输入，负责 bindgen/复制/打包到 `release/`、`dist-web/`，不得再次执行 Cargo 编译；固定 Rust Desktop 启动命令、Web 静态 server 命令、Electron 回滚命令和入口选择条件；Linux 可执行文件启动检查、Web 静态 server 启动检查和恢复路径；CI 预留最终 coverage command 接线；不删除旧栈。 |
| S1-A03 | **共享契约审计：部分完成**。补齐 Electron preload 公开 API、全部 store/service DTO 和黄金 JSON fixture 对照。 | 现有模型测试覆盖主要字段，仍需逐 API 边界确认。 | `contract-audit` | 旧 envelope、备份、sync wire、下载/metadata DTO 读写往返；记录每个保留/变更字段。 |
| S1-A04 | **状态文档收敛：未完成**。把模块测试和产品接线分开记录，消除 `RUST-REFACTOR-STATUS.md` 前后矛盾。 | 现有状态文档同时出现“transport 未实现”和“已实现”的历史描述。 | `migration-ledger` | 每阶段写入真实 diff、测试命令、手测证据和剩余阻断；不把测试通过写成产品完成。 |

#### S1-B：App 启动、存储、设置状态和横向服务

**阶段目标：** Rust App 启动后能读取旧数据、提供真实服务、写回状态，并启动更新/公告/分析/在线刷新/LAN 同步。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S1-B01a | **旧 localforage/IndexedDB 提取：未完成/阻断**。在 Rust hydration 前从 Electron WebView profile/origin 读取旧 localforage/IndexedDB 文档，转换为带文档名的 typed payload；不负责写入 store。 | `NativeDocumentSource::import_legacy` 只能接收调用者已提取的文档，当前没有 WebView bridge、profile/export artifact、提取路径或完成标记。`legacy-storage` 先定义 extractor 输入/输出与 retry marker，`ui-integrator` 负责在 hydration 前调用。 | `legacy-storage` | `src/ui/legacy_storage.rs` 提供唯一 extractor；使用真实导出 fixture 覆盖空库、部分文档、损坏记录和 WebView 读取失败；失败保留原数据并允许下次重试，成功只在 B02a 完整落盘后由调用链标记完成。 |
| S1-B01 | **Hydration 接线：未完成/阻断**。`App` 使用 `hydrate_from`/`provide_app_state_with`，按平台选择 `NativeDocumentSource` 或 `WebDocumentSource`，并在 hydration 前调用 S1-B01a extractor；扩展 `DocumentSource`/store read contract 让坏文档和 I/O 错误进入 `document_errors`，不得用 `.ok().flatten()` 静默当缺失。 | `ui/app.rs` 目前只提供默认空状态；依赖 S1-B01a 的稳定 extraction contract；当前 Native/Web source 会吞掉部分读取错误。 | `app-runtime` | 旧 `.sollin/store`、Zustand envelope、Web legacy key fixture 启动恢复；Desktop 通过 B01a 一次性导入旧 localforage/IndexedDB 本地音乐文档；坏文档/读取失败记录错误但不阻塞其他 store，成功文档仍可恢复。 |
| S1-B02a | **文档写回 facade：未完成/阻断**。为各 store 提供统一的 typed document write/flush contract，不拥有 App 生命周期；失败时保持上一份成功文档并保留可重试的 pending write。 | `to_document` 多数只有测试调用者，没有统一写回 facade；当前 store 可能先更新内存缓存再落盘，失败后丢失 pending；B01a 的提取结果必须先经过本 facade 才能标记迁移完成。 | `storage-runtime` | 逐一覆盖 `ui`、`feature`、`source-switch`、`download`、`auth`、`player`、`user`、`local-music`、`lx-source-config`、`window-state`、`global-shortcuts`、`toggle-source`、`webdav`、`cache-settings`、`audio-cache-settings`、`misc`、`analytics` 的 document round-trip、写入错误保留旧值、flush/delete 行为、失败重试；旧 localforage/IndexedDB 只有全部文档成功落盘才写完成标记。 |
| S1-B02b | **App 生命周期写回：未完成/阻断**。在唯一的 App integrator 中订阅 hydrated state 变更，调用 S1-B02a facade。 | `ui/app.rs` 目前只提供默认空状态，没有 write-back caller。 | `ui-integrator` | 修改→写盘→重启恢复；写失败保留旧数据并可重试；不把未持久化的内存状态报告为成功。 |
| S1-B03 | **设置状态 parity：部分完成**。迁移 `uiStore` 全部字段、默认值和键名，包括 `currentView`、歌词面板、AMLL、背景、窗口字段等。 | Rust `UiSettingsState` 字段不全，theme 默认值、font 上限和 `mainWindowAlwaysOnTop` 键与旧实现不同。 | `settings-state` | 全量旧 UI envelope fixture round-trip；默认值、范围、未知字段、恢复后状态均对照旧实现。 |
| S1-B04 | **API/音频缓存 runtime：部分完成**。实现 Native/Web 可用存储 adapter，接入 `UiServices` 和设置清理入口。 | `AudioCache` 只有内存 storage；App 未提供 `UiServices`，无 IndexedDB/Desktop adapter；`ui-integrator` 必须在 B01 hydration 后注入该 contract。 | `cache-runtime` | 命中、过期、容量淘汰、禁用、读写错误；重启保留范围按 Desktop/Web 契约验证。 |
| S1-B05 | **启动检查与 analytics contract：部分接入**。从启动生命周期调用 update/announcement/analytics，并只定义在线歌单刷新 `OnlinePlaylistRefresh` trait/startup contract；不在 S1 实现具体平台 fetcher。 | `ui-integrator` 尚未调用；公告分页固定第一页；当前 update/announcement 顺序 await；trait 固定在 `services/online_playlist_contract.rs`，具体 fetcher 由 S3-05 提供，hydration 后实际刷新 caller 由 S4-02 提供。 | `startup-services` | 网络失败不阻塞启动；Release 资产选择、fingerprint 已读、最多 10 页公告；启动/播放/搜索/功能事件写本地统计且不新增服务端上报；S1 只交付可由 S3-05/S4-02 消费的 refresh contract。 |
| S1-B06 | **LAN 应用接线：未完成/阻断**。仅 Desktop/native target 启用（迁移后的 Rust Dioxus Desktop host）；hydration 后由 `ui-integrator` 启动 runtime、订阅变更、400ms 延迟推送、状态应用、配置持久化和设备信任。 | 无 App caller/UI；缺 lx-music 兼容桥；revision、favorite journal、platform order 有 parity 风险；Web 不可用 LAN sync，需显示明确不可用状态而非静默启用。 | `sync-runtime` | Rust Desktop host/client fixture、同源/无变化快照丢弃、过期 revision、在线收藏合并与其余指定字段覆盖、设备信任；snapshot 仅含 user favorites/playlists/online playlists/recent/history、feature dislike/search history、部分 UI、下载命名规则、source-switch 设置；明确排除本地音频/本地收藏/WebDAV config/Cookie/播放 URL；验证不传文件、Cookie、播放 URL。 |

### S2：真实播放、LX 音源和音频宿主

**阶段目标：** 把播放纯规则接到真实音频元素，完成 URL 解析、换源、恢复、效果和系统媒体控制所需的稳定 runtime contract。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S2-01 | **Audio host：未完成/阻断**。新增 Dioxus/WebView `<audio>` 元素桥，将 `SessionEffect` 执行到 load/play/pause/seek/volume/rate，并回送事件。 | 当前没有 audio element、WebAudio 或 Media Session caller。 | `playback-host` | 播放/暂停/seek/timeupdate/ended/error；过期请求和 AbortError；Desktop/Web 分别手测。 |
| S2-02 | **生产 PlaybackSourceResolver：未完成/阻断**。在 S3-01 稳定的 provider URL contract 上连接本地 file URL、官方源、findMusic、S2-04 LX sandbox 和 URL cache。 | 目前只有测试用 resolver；provider integration 等 S3-01 稳定 URL facade，LX integration 等 S2-04 稳定 bridge/prelude facade；两条 producer 未稳定前只允许 resolver 规则/fixture 工作，不得猜接口。 | `playback-resolver` | 原平台→跨源→脚本顺序、质量链、无源错误、429 冷却、25 秒超时、全队列失败 Toast；先以 contract fixture 验证，待 S3-01 与 S2-04 完成后接真实 provider/LX。 |
| S2-03 | **播放 parity 修复：部分完成**。输出实际 resolved URL/quality，持久化 sticky source，修复 shuffle history、屏蔽连续歌曲和恢复边界。 | `PlaybackAttemptOutcome` 不带 URL；实际质量未写回；sticky registry 仅内存；`apply_play_outcome` 记录旧歌顺序有误；规则/fixture 可先做，生产 outcome 必须等待 S2-02 resolver、S2-01 host 发布的 contract。 | `playback-parity` | 质量降级提示、URL cache 失效、重启 sticky 选择、上一首历史、连续屏蔽/空队列。 |
| S2-04 | **LX 导入/沙箱/运行时：部分完成/阻断**。导入本地/URL、保存 raw script、启动恢复、`window.lx` prelude、RPC、更新提醒和 source switch 全接入。 | `sandbox_runtime` 未使用完整 prelude；URL source raw script 不可靠持久化；无 UI/host 入口；稳定 bridge/prelude facade 需先交给 S2-02 resolver、S1-B02a storage 和 S4-04 backup service 消费。 | `lx-runtime` | 真实 LX fixture：add/import/remove/switch、musicUrl、HTTP、callback/error、超时、重载、销毁、更新提醒和备份恢复。 |
| S2-05 | **效果/输出设备/睡眠计时器宿主：部分完成**。接入 WebAudio、`enumerateDevices`/`setSinkId`、计时调度和 Toast。 | 只有策略模型；暂停切设备可能错误恢复 playing；ReplayGain、混响、播放速率边界与旧实现有差异；策略/fixture 可并行，生产音频效果必须等待 S2-01 audio host 的 stable element/session contract。 | `audio-effects` | EQ/混响/空间/ReplayGain 2.5 秒采样、设备成功/拒绝/消失、暂停状态保持、倒计时和 song-end 停止。 |
| S2-06 | **压缩/加密歌词解码：未完成/阻断**。接入 QQ QRC、酷我 KRC、酷狗 KRC/QRC 等主进程解码语义，并提供 Desktop IPC 与 Web/无原生模块的 JavaScript/其他可用回退。 | 当前 Rust 只有歌词解析/转换，没有 `qrc_decode.node` 等真实 decoder bridge；缺失原生资源不得伪造成功。 | `lyrics-decoder` | 真实压缩/加密 fixture、解码错误、缺少 `build/Release/qrc_decode.node` 时的回退/明确不可用、Desktop/Web 能力边界；无歌词仍不阻塞播放。 |

### S3：在线平台、搜索发现和网易云认证

**阶段目标：** 完成五平台服务契约并让搜索/详情/网易云页面能消费真实 provider。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S3-01 | **五平台 provider 完整度：部分完成**。补齐歌曲/专辑/歌单/榜单/推荐/歌手/详情/评论/热门评论 API；MV 仍限网易云专属链路。 | 当前仅歌曲搜索较完整、四平台专辑搜索和 QQ 专辑详情；playlist/toplist/detail 多处明确 not supported。WASM/Web 只能激活实际允许 CORS 的 endpoint；每个平台的浏览器拒绝都必须记录为该平台外部阻断，不能用 Desktop 请求替代。 | `platform-providers` | 每个平台真实请求参数、签名/解密、响应映射、分页、空/失败分支；Desktop/WASM 各有本地响应 fixture 和 endpoint/CORS 结果；真实网络作为外部验证。不要为保持五平台对称而增加跨平台 MV 能力。 |
| S3-02 | **搜索服务接线：部分完成**。SearchController 接入 Search 页面、搜索历史、缓存、dislike 过滤、stale request 防护和分页追加。 | 页面未调用 controller；聚合歌曲 `has_more=false`；聚合专辑/歌单会覆盖旧页；request_id 未使用；页面/provider 接入必须等待 S3-01 稳定 API contract，规则和 fixture 可并行先做。 | `search-discovery` | 五平台单搜/聚合、page 1/page 2 追加、缓存失效、快速改词不被旧结果覆盖、20 条搜索历史。 |
| S3-03 | **网易云认证与登录后 API：部分完成/阻断**。实现 QR 803 Set-Cookie、Cookie 登录、账号校验、Web 支持和登录后缓存。 | `qr_status` 丢弃 response headers；auth 仅 native；无 LoginModal/轮询/登录门槛。`platform-providers` 先发布共享 native/WASM HTTP boundary，随后 `netease-auth` 消费该 contract；Web 端不得假定浏览器可直连受限 endpoint。 | `netease-auth` | QR 800/801/802/803、过期/无效 Cookie、账号失败、歌单/每日推荐/FM/like 状态；Desktop/Web 分别记录可用 endpoint、CORS 失败和恢复条件。 |
| S3-04 | **网易云专属能力：未完成**。云歌单 CRUD、歌曲增删/公开、MV 搜索/播放、resource comments、歌手/专辑相关接口。 | 页面和 modal 不存在，auth API 仍缺旧 `neteaseAuth.ts` 的多个调用；provider detail/comment contract 等 S3-01，登录后调用等 S3-03 auth facade。 | `netease-domain` | 权限/网络错误、分页、云喜欢与应用收藏双状态、MV 成功/空/失败/关闭。 |
| S3-05 | **在线歌单真实导入：部分完成**。实现 S1-B05 的 concrete detail fetcher、封面补全/网关封面回退和可供 S4-02 调用的 `fetchImportedOnlinePlaylist → api.getPlaylistDetail` service。 | 依赖 S1-B05 refresh trait 和 S3-01 provider detail contract；当前只有转换规则和 FakeFetcher。 | `online-playlist-service` | source+externalType+sourceId 去重、空 sourceId fallback、12 小时刷新、失败保留时间、转换本地歌单；不在本任务写 App hydration 或页面。 |

### S4：本地音乐、用户库、下载、备份与 WebDAV

**阶段目标：** 让本地文件和数据管理功能从规则模块进入 Desktop/Web 页面和持久化调用链。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S4-01 | **本地音乐端到端：部分完成/阻断**。目录选择、扫描、重扫、移除、标签编辑、封面/歌词展示、播放入口和 Electron 等价能力。 | 页面只读 AppState；无 IPC/command caller；`SCAN_CONCURRENCY=6` 未实际并发；无 `afconvert` 兜底；本地文件目录/写标签仅 Desktop，Web 必须显示“不支持”并保持入口可理解。 | `local-music` | 多目录/取消/无权限/坏文件、内嵌/外置优先级、标签写回读回、macOS 转码、非 macOS 错误、真实播放；播放入口等待 S2-02 resolver/S2-01 host。 |
| S4-02 | **用户库规则与应用 service：部分完成**。收藏、歌单 CRUD/排序/移动、最近/历史、在线歌单导入/转换/自动刷新和持久化写回；在 hydration 完成后由 `services/library_application.rs` 作为唯一 caller 调用 S3-05 fetcher。 | 依赖 S1-B02b 写回 facade、S1-B05 refresh contract 和 S3-05 concrete fetcher；页面入口由 S5-06 负责；`movePlaylistBetweenSections` 同区/无目标行为与旧实现不一致；在线封面 fallback 缺失。 | `library-rules` | 收藏双状态、歌单操作、50/200 上限、same-section/no-target no-op、重启恢复和真实播放写历史；验证刷新失败保留旧时间戳。 |
| S4-03 | **下载产品链路：部分完成/阻断**。在线 URL/歌词/封面解析、目录选择、任务列表、进度、取消、删除、打开目录、错误提示。 | transport/service/files 已有；无高层 downloadManager caller、页面和 preload/main 接线；URL/歌词/封面解析等待 S3-01 provider 与 S2-02 resolver contract。 | `download-runtime` | Desktop 在线/本地下载、断网、写入失败、取消清理、元数据 warning 仍 completed、历史 100 条；Web 明确不支持。 |
| S4-04 | **备份/WebDAV 应用 service：部分完成/阻断**。离线 JSON、WebDAV 配置/上传/下载/删除、选择性恢复、真实 store 写回；不拥有 Settings/BackupModal UI。 | 依赖 S1-B02a typed write/flush facade 提供 staging/commit/rollback transaction、S2-04 LX facade 和 S3-03 auth validation；`BackupAppState` 仅内存；Cookie 未真实验证；当前跨 store 恢复非原子；导出遗漏 `auth.like_song_ids` 等契约。`backup-runtime` 负责按文档集合 staging、单一 commit marker 和失败清理，不另造第二存储格式。 | `backup-runtime` | Golden fixture 明确可恢复项为 onlineFavorites、onlinePlaylists、neteaseCookie、lxSources，并逐项断言 `auth.like_song_ids`/云喜欢列表 round-trip；备份不恢复 localFavoriteSongIds、localPlaylists、普通设置和 WebDAV 连接配置；恢复后异步封面补全。另测旧 JSON、空选择、权限失败、Cookie 无效保持未登录、LX 失败回滚全部 staged documents、恢复后重启仍存在并可重试；输出稳定 UI facade 供 S5-07 消费。 |

### S5：Dioxus 页面、歌词/评论、设置和桌面交互

**阶段目标：** 让 21 个旧路由、播放器、歌词评论、设置和桌面控制成为可操作 UI。页面代理只写自己的页面/组件；`app.rs` 的路由注册和最终 Shell 仍由 `ui-integrator` 单独整合。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S5-01 | **共享组件：未完成**。SongRow、CoverImage、搜索控件、Toast、Tooltip、空/错/加载态和可访问性。 | 目前只有简化 `shared.rs`；歌曲按钮不播放。 | `ui-shared` | 组件状态、键盘/无障碍、空态和 action contract；页面可注入真实 song/actions。 |
| S5-02 | **播放器 UI：未完成/阻断**。底部播放器、队列、音质、换源候选/拒绝、音量/进度/模式、Media Session。 | 没有 audio host/resolver 接线；现有 PlayerBar 只改 session。 | `ui-player` | 真实播放主链、切歌、错误恢复、SourceSwitchPopover、桌面/Web media controls。 |
| S5-03 | **歌词/评论 UI：未完成/阻断**。四类歌词播放器、逐词/翻译/罗马音、评论分页/热门/点赞、桌面歌词窗口。 | `components/lyrics`、`comments.rs`、桌面歌词 IPC 均缺失；网易云 resource comments 缺失；加密歌词消费 S2-06 decoder；UI adapter 等待 S5-08 发布 `desktop/lyrics.rs` backend contract。 | `ui-lyrics-comments` | 播放后自动加载、无歌词降级、五平台评论分页、QQ/酷我/酷狗 decoder fixture 接入、桌面歌词锁定/穿透/置顶/位置、macOS 菜单栏。 |
| S5-03a | **歌词解码服务接线：未完成/阻断**。把 S2-06 的压缩/加密 decoder 接入播放成功后的 lyric service；Login/MV/Backup 等 modal 不计 route。 | 依赖 S2-06 decoder contract；歌词解析已有规则但没有 QQ/酷我/酷狗加密解码入口。 | `ui-lyrics-comments` | 每种受支持歌词格式从平台响应到可渲染模型的 fixture；decoder 缺失/解码失败展示可理解的空歌词状态且不阻塞播放。 |
| S5-04 | **发现和详情页面：未完成**。Home、Search、PlaylistExplore、Toplist、ToplistDetail、Artist/Album/Online detail。 | 当前页面空 `Vec<Song>` 或只显示 ID；依赖 S3 provider 和 S5 shared。 | `ui-discovery` | 首屏请求、分页追加、播放/收藏/错误/空态、五平台目标逐项截图和手测。 |
| S5-05 | **网易云页面：未完成**。NeteaseHome、LoginModal、NeteasePlaylistDetail、DailyRecommend、PersonalFM、MV modal。 | 依赖 S3-03/S3-04；当前全部占位。 | `ui-netease` | 登录门槛、轮询、歌单编辑、FM trash/like、MV 成功/空/失败/关闭。 |
| S5-06 | **本地库/歌单/下载页面：未完成**。LocalMusic、Library、Favorites、LocalFavorites、PlaylistDetail、MyOnlinePlaylistDetail、Recent、Downloads。 | 依赖 S4 service；当前仅静态列表/摘要。 | `ui-library-pages` | 目录、标签、收藏、歌单操作、在线导入、下载任务和重启状态。 |
| S5-07 | **设置页面：未完成/阻断**。主题、字体、歌词、窗口、快捷键、音频、缓存、WebDAV、备份、同步、LX、诊断；`BackupModal` 由本任务唯一拥有。 | 没有 `/settings` 或 modal；`SettingsSummary` 不是设置页；依赖 S1/S2/S4 和 desktop contract。 | `ui-settings` | 每个设置入口可操作、保存、恢复和显示明确成功/失败；BackupModal 消费 S4-04 facade；Web/Desktop 能力范围一致。 |
| S5-08 | **桌面系统：部分完成/外部验证**。单实例、窗口状态、迷你模式、托盘、全局快捷键、媒体控制、透明度、关闭行为和 `desktop/lyrics.rs` backend contract。 | `desktop/mod.rs` 主要是纯契约；没有 tray/hotkey 注册，mini/hide 只隐藏窗口，opacity 明确 unsupported。 | `desktop-host` | Linux 实机；Windows/macOS 对应窗口、托盘、快捷键、Dock/缩略图、桌面歌词 backend 与 UI adapter 合作验收。 |

### S6：集成收口、质量审查和发布准备

**阶段目标：** 完成从 Rust 入口到发布资产的全链路验收，并在证据充分后退役旧栈。

| ID | 任务与状态 | 阻断/依赖 | owner | 测试范围与验收 |
| --- | --- | --- | --- | --- |
| S6-01 | **全量验收矩阵准备：未开始**。按功能流程文档建立播放、在线、本地、歌词、数据、桌面六组输入/输出/平台记录；实际运行延期到最终门禁。 | 依赖 S1–S5 全部完成。 | `release-integrator` | 逐项覆盖 21 个 route：`/`, `/search`, `/local`, `/library`, `/favorites`, `/local-favorites`, `/recent`, `/downloads`, `/playlist/:id`, `/netease-playlist/:id`, `/online-playlist/:platform/:id`, `/online-album/:platform/:id`, `/my-online-playlist/:id`, `/netease-home`, `/personal-fm`, `/toplist`, `/toplist-detail/:platform/:id`, `/artist/:id`, `/album/:id`, `/playlist-explore`, `/daily-recommend`；Login/MV/Backup 为 modal，不计 route。验证旧 HashRouter 的 hash deep-link、刷新恢复和 Rust Router 的等价 URL/回退行为。每项有动作、预期、证据位置和失败恢复条件；记录 Web 不支持本地目录/LAN 的入口反馈；不填写虚构通过结果。 |
| S6-02 | **发布配置审查：未完成**。审查 Desktop/Web/Windows/macOS 构建入口、发布资产、数据迁移和回滚路径；不在本阶段执行构建。 | 当前仅 Linux Desktop/WASM 有历史证据；Windows/macOS 尚未验证；WASM bindgen/bundler 工具必须在本机/CI 已缓存且版本固定，禁止隐式在线安装。 | `build-release` | 固定 `scripts/build-rust-release.sh --offline` 与 wasm-bindgen/bundler/tool version 和产物路径，供最终门禁调用；外部平台或离线工具缺失时记录 owner/resume condition。 |
| S6-03 | **覆盖命令与 fixture：阻断**。根据 S1-A01 contract 实现唯一 `bash scripts/rust-coverage-gate.sh`、四维阈值读取和故意未覆盖 fixture；实际覆盖门禁延期到最终批次。 | Rust statements 语义和工具尚未确定；CI 文件由 `build-release` 接线，本任务只交付 runner、命令和 threshold contract。 | `quality-coverage` | fixture 能证明低于任一门槛会失败；更新 `.coverage-thresholds.json.enforcement.command` 为该脚本，提交 CI 接线请求给 `build-release`，最终命令直接调用该脚本；不得把 regions 冒充 statements 或静默改阈值。 |
| S6-04 | **旧栈退役准备：未开始**。形成 React/Electron 生产入口、依赖、数据恢复和可回滚发布包清单；最终门禁通过后才删除。 | 必须先有 Rust 等价证据、数据恢复路径和发布包。 | `release-integrator` | `rg` 检查项、删除顺序和回滚步骤齐全；本阶段不删除旧栈。 |

## 6. 子代理并行分工规则

### 6.1 推荐角色

| 角色 | 负责阶段/任务 | 主要文件边界 |
| --- | --- | --- |
| `legacy-storage` | S1-B01a | `ui/legacy_storage.rs` 及其确定性导出 fixture；只生产 localforage/IndexedDB extraction contract，不写 `ui/app.rs` 或 native store。 |
| `app-runtime` | S1-B01 | `services/hydration.rs` 与 `ui/state.rs` 的 hydration-facing types/注入接口；只消费 `legacy-storage` contract，不写 `ui/app.rs`，由 `ui-integrator` 接线。 |
| `storage-runtime` | S1-B02a | `local_storage.rs`、typed document write/flush facade 与跨文档 staging/commit/rollback transaction；消费 legacy extraction，不拥有 `local_storage_web.rs`、App 生命周期或缓存 adapter。 |
| `settings-state` | S1-B03 | `settings/**`（不含由 `build-release` 注册的 `settings/mod.rs`）与 settings migration fixtures；不写 `ui/app.rs` 或 Settings 页面。 |
| `cache-runtime` | S1-B04 | `cache_service.rs`、`audio_cache.rs`、`local_storage_web.rs` Native/Web cache adapters 与 `UiServices` cache contract；不写 `local_storage.rs`、`ui/services.rs`、startup 或 `ui/app.rs`，由 `ui-integrator` 注入。 |
| `startup-services` | S1-B05 | `services/startup.rs`、`services/updates.rs`、`services/announcements.rs`、`services/analytics.rs`、`services/online_playlist_contract.rs` 和 refresh trait；不写 `services/mod.rs`、`services/online_playlist_refresh.rs` 或 `ui/app.rs`，由 integrator 调用/注册。 |
| `sync-runtime` | S1-B06 协议/service 部分 | 仅 `sync/**` 协议、runtime、service 和其 fixture（不含由 `build-release` 注册的 `sync/mod.rs`）；不写 `settings/**`（由 `settings-state`）、`ui/app.rs` 或 settings UI。 |
| `playback-host` | S2-01 | `ui/components/player/audio_element.rs`、`ui/components/player/audio_element_bridge.rs`、音频事件 bridge；只消费 session/resolver contract，不改队列或 provider。 |
| `playback-parity` | S2-03 | `playback/orchestrator.rs`、`playback/queue.rs`、`playback/source_switch.rs`、`playback/runtime.rs` 的 sticky registry/persistence 及相关 fixtures（不含由 `build-release` 注册的 `playback/mod.rs`）；不写 audio element 或 provider。 |
| `playback-resolver` | S2-02 | 新建 `playback/resolver.rs` 并维护 `PlaybackSourceResolver` 实现；消费 `music_api`、本地资源和 LX bridge 的稳定 API，不写 `playback/mod.rs`、`runtime.rs`、`session.rs`、`ui/app.rs`。 |
| `lx-runtime` | S2-04 | `lx_source/**`（不含由 `build-release` 注册的 `lx_source/mod.rs`）、`ui/components/lx_runtime.rs`、LX iframe bridge fixtures；负责 script library/iframe bridge，不写播放器 orchestrator/session。 |
| `audio-effects` | S2-05 | `playback/effects.rs`、`playback/output_device.rs`、`playback/sleep_timer.rs` 与 audio host service contract；不写 `playback/mod.rs`、`settings/**` 或 `ui/components/settings/**`（设置 UI 由 `ui-settings` 消费）。睡眠 timer 的 UI/Toast caller 由 `ui-integrator` 接线。 |
| `lyrics-decoder` | S2-06 | `lyrics/decoder.rs`、`lyrics/decoder_host.rs` 与 decoder fixtures；不写 `lyrics/mod.rs`（由 `build-release` 注册）或歌词 UI，由 S5-03a 消费稳定 decoder contract。 |
| `platform-providers` | S3-01 | `music_api/**`（不含由 `build-release` 注册的 `music_api/mod.rs`）、`lyrics/providers/**`（不含 `lyrics/providers/mod.rs`）、`lyrics/service.rs`、评论/详情 provider；共享 HTTP contract 先由 owner 确认。 |
| `netease-auth` | S3-03 | `netease/auth.rs`、`netease/auth_dto.rs`（auth request/response mapping）和 Cookie/session contract；不写 `netease/mod.rs`（由 `build-release` 注册）或 S3-04 domain methods；Web HTTP boundary 与 `platform-providers` 协调后由本 owner 实现 auth 调用。 |
| `netease-domain` | S3-04 | `netease/domain.rs`、`netease/domain_dto.rs` 的 domain-specific request methods；消费 S3-03 auth facade，不改 `netease/mod.rs`、`netease/auth.rs`、`netease/auth_dto.rs` 或共享 auth DTO；页面由 `ui-netease` 消费。 |
| `search-discovery` | S3-02 | search controller 与 search fixtures；消费 S3-01 provider contract，不写页面壳。 |
| `online-playlist-service` | S3-05 | `services/online_playlists.rs`、`services/online_playlist_refresh.rs` 的 concrete fetcher/refresh implementation/facade（不含由 `build-release` 注册的 `services/mod.rs`，也不改 `online_playlist_contract.rs`）；消费 S1-B05 在该文件定义的 `OnlinePlaylistRefresh` trait，不重新定义 contract，不写 `library.rs`、`services/library_application.rs` 或页面壳。 |
| `local-music` | S4-01 | `local_music/**`（不含由 `build-release` 注册的 `local_music/mod.rs`）、目录/metadata service；不写 UI registry。 |
| `library-rules` | S4-02 | `library.rs` 与 `services/library_application.rs` hydration 后 application caller；只消费 `online-playlist-service` facade，不改其 producer 文件或任何 Dioxus 页面。 |
| `download-runtime` | S4-03 | `download/**`（不含由 `build-release` 注册的 `download/mod.rs`）、下载 service；标签写入复用 local metadata。 |
| `backup-runtime` | S4-04 | `backup/**`（不含由 `build-release` 注册的 `backup/mod.rs`）、WebDAV 应用 service；不写 `ui/app.rs` 和 settings component，UI由 `ui-settings` 消费。 |
| `ui-shared` | S5-01 | `ui/components/shared.rs`、`ui/components/common/**`；不得改页面状态。 |
| `ui-player` | S5-02 | `ui/components/player/**`，但不含由 `playback-host` 独占的 `audio_element.rs`、`audio_element_bridge.rs` 及其 tests；不得改 shared、lyrics 或页面状态。 |
| `ui-lyrics-comments` | S5-03/S5-03a | `ui/components/lyrics/**`、`ui/components/comments.rs`、`ui/components/lyrics/desktop_adapter.rs`；不得改 `desktop/**`、player/shared 或 `ui/app.rs`。 |
| `ui-discovery` | S5-04 | `ui/pages/discovery/**`；不得改其他页面、组件或 `ui/app.rs`。 |
| `ui-netease` | S5-05 | `ui/pages/netease/**`、`ui/components/netease/**`（Login/MV modal files）；不得改 `netease/**` service 或 `ui/app.rs`。 |
| `ui-library-pages` | S5-06 | `ui/pages/library/**`、`ui/pages/playlists/**`、`ui/pages/downloads/**`、`ui/pages/recent.rs`；不得改 `library.rs`/`library_service.rs`、下载 service 或 `ui/app.rs`。 |
| `ui-settings` | S5-07 | `ui/pages/settings/**`、`ui/components/settings/**`（含唯一 BackupModal）；不得改 backup service、settings state 或 `ui/app.rs`。 |
| `desktop-host` | S5-08 | `desktop/**`（不含由 `build-release` 注册的 `desktop/mod.rs`）、平台适配；不另建第二 Tao/Wry event loop。 |
| `ui-integrator` | S1/S5/S6 集成 | 全程唯一写 `ui/app.rs`、`ui/mod.rs`、`ui/components/mod.rs`、`ui/pages/mod.rs`、`ui/services.rs` 的 injection wiring 和最终 Shell；消费 app-runtime/cache/startup/sync 提供的 contract。其他 crate parent registry（如 `services/mod.rs`、`music_api/mod.rs`、`playback/mod.rs`）不属于本 owner。 |
| `quality-coverage` | S1-A01/S6-03 | 仅 `scripts/rust-coverage-gate.sh`、coverage fixture 和 threshold command contract；不写 CI、Cargo 或发布脚本。 |
| `build-release` | S1-A02/S6-02 | 唯一拥有 `Cargo.toml`、`Cargo.lock`、`src/lib.rs`、`src/main.rs`、所有非 UI crate parent registry `mod.rs`（包括 `desktop/mod.rs`、`domain/mod.rs`、`download/mod.rs`、`local_music/mod.rs`、`lx_source/mod.rs`、`lyrics/mod.rs`、`lyrics/parse/mod.rs`、`lyrics/providers/mod.rs`、`model/mod.rs`、`music_api/mod.rs`、`netease/mod.rs`、`playback/mod.rs`、`services/mod.rs`、`settings/mod.rs`、`sync/mod.rs` 等）、`scripts/build-rust-release.sh`、`electron/main.ts` production-entry wiring、CI/build/package 配置和发布资产；负责把 quality-coverage 的稳定命令接入 CI。其他 owner 通过变更请求提交依赖/注册需求，不直接改这些文件。 |
| `release-integrator` | S6-01/S6-04 | 仅验收矩阵、失败记录、旧栈退役清单与回滚说明；不写 coverage、CI 或发布配置。 |
| `contract-audit` / `migration-ledger` | S1-A03/S1-A04 | `docs/` contract fixtures and status ledger only; no production Rust ownership. |

### 6.2 并行边界

1. 同一阶段可以同时启动多个角色，但每个生产文件只有一个写入 owner。
2. 共享接口先由 producer 写出并通过代码审查和测试设计审查，再由 consumer 接入；消费者不得猜测接口。
3. 子代理不得删除 `src/`、`electron/` 或 `target` 以外的内容，不得修改无关格式，不得用 mock 代替真实外部协议。
4. 子代理提交报告必须包含：旧入口、Rust 文件、测试/手测动作、实际结果、剩余依赖。测试通过不等于 UI 或宿主接线通过。

## 7. 六阶段一次性编译策略

目标是先完成 S1–S6 的高质量代码和测试，再只进行一次统一的全量编译/测试批次，避免每个代理、每个修复或每个阶段反复生成大型 Rust 编译产物。

**执行决策记录（2026-12-25）：** 用户明确选择“阶段内只写测试和实现，不运行 Cargo；最终统一编译”，并接受没有逐项红灯证据。以下规则据此约束本次重构；它不改写仓库长期 TDD 标准，只定义本轮在磁盘约束下的验证边界。

### 7.1 S1–S6 执行规则

1. **按用户已确认的低磁盘边界执行：阶段内只写代码和测试，不运行 Cargo 编译型命令。** 每个 owner 先读旧入口和调用者，再先写覆盖成功、边界、错误/恢复和持久化契约的测试与最小 fixture，随后实现代码。用户已明确选择“只在最终门禁编译”，因此本轮接受不提供逐项 TDD 红灯证据，不得在阶段记录中声称已观察失败；阶段内禁止 `cargo test`、`cargo check`、`cargo clippy`、`cargo build` 和 coverage instrument。该决定覆盖仓库通用 TDD 提示的本次执行边界，最终门禁仍必须验证全部测试。
2. **允许不产出 target 的质量检查。** 可使用文本/JSON fixture 审查、代码 review、`cargo fmt --check`、`cargo metadata --no-deps` 和脚本级 schema 检查；这些检查不能替代最终编译和测试。
3. **阶段完成以审查和验收记录为准。** coordinator 在每个阶段冻结写入，检查任务是否有测试、测试是否覆盖错误分支、接口是否有真实消费者、阻断是否有 owner/resume condition；不在阶段末启动局部 Cargo 测试。
4. **并行写入、串行收口。** 同一阶段可由多个子代理并行实现不重叠文件；共享 registry、`ui/app.rs`、Cargo/CI 和公共 DTO 各自只有一个 owner。阶段 coordinator 负责冻结后进入下一阶段，迟到改动必须回到原 owner 处理。
5. **不创建阶段 target。** S1–S6 期间不生成或保留 `target`。最终门禁前再设置 `CARGO_TARGET_DIR="$PWD/target"`、`CARGO_INCREMENTAL=0`、`CARGO_BUILD_JOBS=1`（磁盘允许时为 2）和 `--offline`。最终门禁后，如无运行进程，再删除可重建的 `target`。
6. **测试质量优先于测试数量。** 测试必须使用确定性输入；协议用本地 TCP/WebDAV fixture，文件功能用临时目录和最小音频 fixture，外部平台用真实响应 fixture；不得用“成功 mock”掩盖未实现的网络、WebView、音频或系统行为。每个任务至少覆盖 happy path、边界、失败和恢复路径，并标注其证据等级。
7. **最终批次磁盘策略。** 启动前记录 `df -Pk .`，可用空间低于 24 GiB 时暂停并由 coordinator 先删除旧的可重建 `target`/coverage 产物；批次中保持 `CARGO_INCREMENTAL=0`、`CARGO_BUILD_JOBS=1`，每个命令顺序完成。若 debug test/clippy 后可用空间低于 18 GiB，只删除 `target/debug/incremental` 和已完成的临时 coverage 文件，再继续 release/WASM 构建；不得删除源码、Cargo.lock、fixture 或恢复所需发布资产。最终报告记录空间前后值和实际删除路径。

### 7.2 阶段测试范围（先写后统一执行）

| 阶段 | 必须先完成的测试与 fixture | 统一验收重点 |
| --- | --- | --- |
| S1 | DTO/JSON round-trip、legacy envelope/key 迁移、hydration、旧 localforage/IndexedDB 本地音乐导入、存储失败保留、设置默认值、同步快照契约。 | 启动能读旧数据，状态能写回；IndexedDB 迁移成功后落盘，失败不移除旧数据并可重试。 |
| S2 | 队列/竞态/超时/换源、音频事件、LX RPC、歌词解析、扫描/metadata、效果和输出设备边界。 | 播放、LX、音频宿主和本地规则接口可被真实消费者调用。 |
| S3 | 五平台请求/响应 fixture、网易云 QR/Cookie、评论/分页、在线歌单 fetch；下载、备份/WebDAV、LAN、LX 只消费各 producer 已发布的 fixture/contract，不在 S3 改写其生产文件。 | 外部服务 facade 的 wire、错误和取消语义稳定；S4/S1/S2 owner 在各自阶段完成应用接线。 |
| S4 | 本地文件/标签、用户库 CRUD/排序、下载临时文件、备份恢复原子性、WebDAV 权限和同步冲突。 | Desktop 文件与数据服务能接入 AppState 和持久化。 |
| S5 | Dioxus 组件/页面状态、路由交互、播放器/歌词/评论/设置操作、目录/窗口/托盘/快捷键 adapter。 | 21 条路由和关键桌面交互有真实调用链，非结构占位。 |
| S6 | 全流程验收矩阵、旧数据/备份/sync 回环样例、失败记录、覆盖工具验证 fixture、发布切换检查。 | 所有代码和测试冻结，形成最终 gate 输入；不在本阶段编译。 |

### 7.3 最终统一全量门禁与失败修复规则

S1–S6 全部完成、写入冻结且测试审查通过后，coordinator 启动**唯一的最终门禁阶段**，先执行一次全量候选批次；所有编译型检查在该阶段内顺序执行，共用同一个 target。若失败，先按失败日志把问题归还对应 owner，合并最小修复并保留同一 target；不得为每个任务循环编译。修复后只重跑受影响的检查：若改动触及公共 DTO、Cargo/CI、覆盖 runner、App 注册或跨阶段接口，则重跑完整候选批次；否则可重跑对应的 fmt/test/clippy/web/desktop/coverage 子命令。只有修复后的最终候选全部通过，才记录门禁通过；因此“只在最后编译”指只在 S6 末启动编译阶段，不阻止必要的失败修复重跑。

```bash
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS=1

cargo fmt --manifest-path Cargo.toml --check
cargo test --offline --manifest-path Cargo.toml --no-fail-fast
cargo clippy --offline --manifest-path Cargo.toml \
  --all-targets --features desktop -- -D warnings
cargo check --offline --manifest-path Cargo.toml \
  --no-default-features --features web --target wasm32-unknown-unknown
cargo build --offline --manifest-path Cargo.toml --release --features desktop
# 生成供打包脚本复用的 release WASM；脚本不得再次执行 Cargo 编译。
cargo build --offline --manifest-path Cargo.toml --release \
  --no-default-features --features web --target wasm32-unknown-unknown
# 生成可运行 Desktop/Web 发布资产（S1-A02/S6-02 owner 提供该脚本）。
bash scripts/build-rust-release.sh --offline
# 最后执行唯一四维 100% coverage gate；不能用 regions 冒充 statements。
bash scripts/rust-coverage-gate.sh
```

最终批次还要补充真实 Desktop 启动、`dist-web/` 静态 server 启动、关键路由、WebView LX fixture、音频设备、Linux 窗口/托盘和 Windows/macOS runner 验收。`cargo test` 通过不等于这些平台或视觉验收通过。`scripts/build-rust-release.sh` 必须在报告中列出 `release/` 与 `dist-web/` 的实际入口和恢复路径。

**失败后的重验映射：** 所有 `src/**/*.rs` 生产代码变更至少先跑 `cargo fmt --check`、受影响测试、Desktop Clippy 和对应 Desktop/WASM check；下表再列额外的构建、coverage 和人工证据。若无法判断受影响目标，按完整候选批次处理。

| 变更范围 | 至少重跑 | 还要重验 |
| --- | --- | --- |
| `src/model/**`、`src/services/**`、`src/library.rs`、`src/sync/**`、公共 DTO/协议 | fmt、完整 `cargo test`、Desktop Clippy、WASM check/build、Desktop release build、`build-rust-release.sh`、coverage | 受影响的旧 JSON/备份/LAN 回环、Desktop/Web 启动与路由调用链 |
| `Cargo.toml`、`Cargo.lock`、`src/lib.rs`、`src/main.rs`、CI 或 build/package 脚本 | 完整统一批次（含 Desktop/WASM build、发布脚本、coverage） | Desktop/Web 启动、静态 server、安装/回滚入口 |
| `scripts/rust-coverage-gate.sh`、`.coverage-thresholds.json` 或 coverage fixture | coverage runner、故意未覆盖 fixture；若命令/依赖变更则完整统一批次 | 四维指标语义、阈值阻断和 coverage 报告原文 |
| `ui/app.rs`、父 `mod.rs`、页面/播放器/设置/桌面组件 | fmt、受影响测试、Clippy、WASM check/build、Desktop release build、`build-rust-release.sh`；跨注册/公共 contract 时完整批次 | 受影响 route、真实 Desktop/Web 交互、WebView/音频/平台手测 |
| 其他 `src/**/*.rs` 或生产资源未被上面模式精确覆盖（例如 `playback/orchestrator.rs`、`music_api/providers.rs`、`local_music/metadata.rs`、`backup/**`、`settings/**`） | fmt、完整 test/Clippy、Desktop/WASM check/build、Desktop release build、发布脚本；无法归类时完整统一批次 | 由 S6-01 矩阵标记的所有受影响人工场景（播放/Web CORS/文件标签与 afconvert/备份恢复/设置路由等）；旧证据不自动复用 |
| 外部平台 fixture、WebDAV/LAN/LX/WebView/OS adapter | 对应协议/fixture 测试 | 该平台的真实手测；旧手测证据因输入/宿主变化自动失效 |

### 7.4 阶段记录

每个阶段只记录：参与代理、修改文件、测试设计/fixture、代码审查结论、人工验收动作、未完成项及阻断恢复条件。最终门禁再记录编译、测试、coverage 和平台结果；不要在阶段记录中填写虚构的“通过测试数量”。

## 8. 统一验收标准

### 功能验收

- 播放：原源成功、质量降级、findMusic/LX 换源、全部源失败、AbortError、队列四模式、最近/历史上限和本地转码边界。
- 在线：五平台歌曲/专辑/歌单/榜单/详情、聚合分页、缓存失效、搜索历史、空/错/加载态。
- 网易云：QR/Cookie 登录、账号校验、歌单操作、每日推荐、FM、云喜欢、MV 和评论。
- 本地：多目录、取消/无权限、损坏文件、标签/封面/歌词优先级、写回、播放和 OS 兜底。
- 数据：备份选择/恢复、WebDAV 权限失败、Cookie 校验、LX 恢复、LAN 冲突/去回环/设备信任；不传输音频文件、播放 URL 或 Cookie 到 LAN。
- UI/桌面：所有路由可操作，播放器/歌词/评论/设置可见且反馈明确；托盘、快捷键、窗口、桌面歌词和输出设备按平台验收。

### 质量验收

- 真实旧数据和黄金 JSON 不改变字段名、空值语义、排序和时间单位。
- 失败路径返回用户可见、与旧行为一致的错误；不添加静默 fallback 或伪造成功。
- 所有新的外部边界只校验一次，内部使用强类型；不使用 `any` 或无依据的兼容包装。
- 旧 React/Electron 入口只有在 S6 后的最终全量回归和覆盖门禁通过后才可移除。

## 9. 当前外部阻断及恢复条件

| 阻断 | 影响 | 负责人 | 恢复条件 |
| --- | --- | --- | --- |
| Rust statements coverage 语义/工具未确定 | S1-A01、S6-03、最终发布 | `quality-coverage` → 主代理 | 找到可信测量方案，或向用户提交唯一影响验收合同的决策。 |
| Windows/macOS 环境不可在当前 Linux 主机证明 | S5-08、S6-02 | `desktop-host`/`build-release` | 对应平台 runner 或用户提供的验收环境可用。 |
| 浏览器网易云认证的 CORS/HTTP endpoint 能力 | S3-03、S5-05 Web 路径 | `netease-auth`（与 `platform-providers` 共同定义 boundary） | WASM HTTP boundary 或受支持的代理 endpoint 可用，并在浏览器静态 bundle 中完成一次 QR/Cookie 验收；若 endpoint 拒绝 CORS，只能把 Web 登录标为外部阻断，不能以 Desktop 结果替代。 |
| 旧 Electron WebView profile/localforage/IndexedDB 提取能力 | S1-B01a、S1-B01 | `legacy-storage` → `ui-integrator` | 提供旧 WebView origin/profile 或一次性导出 artifact，并允许 bridge 在 hydration 前读取；读取失败时保留源数据、记录具体错误、下次启动可重试。没有 profile/bridge 时不能宣称迁移完成。 |
| wasm-bindgen/bundler 与离线 Web 发布工具 | S1-A02、S6-02、最终 Web build | `build-release` | 在 CI/主机缓存固定版本并通过 `--offline` preflight；工具不可用时阻断 Web 发布验收，不通过隐式网络安装或只运行 `cargo check` 替代。 |
| macOS `afconvert` 与本地文件权限 | S4-01 本地播放/转码 | `local-music` + `desktop-host` | 提供 macOS runner、`afconvert` 和可读写测试目录；在对应平台验证转码成功、权限拒绝和非 macOS 明确错误，Linux 结果不能替代。 |
| 官方平台/LX 外部服务波动、限流、Cookie 权限 | S2/S3/S4 在线 E2E | provider/auth owner | 使用真实协议 fixture 完成离线回归；真实服务恢复后补平台手测，不用 mock 宣称通过。 |
| WebView 媒体设备/系统托盘权限 | S2-01、S2-05、S5-08 | `playback-host`/`desktop-host` | 目标 WebView/OS 提供能力并完成实际交互验证。 |

本文件完成后，下一步应从 S1 开始：先补 App hydration 和测试设计/验收记录，再按依赖启动 S2、S3、S4 的并行工作单元。S1–S6 的代码和测试全部完成后，才启动唯一的最终全量编译/测试批次；在此之前不得因为静态检查或测试代码数量而宣布重构完成。
