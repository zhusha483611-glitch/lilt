# Rust 重构阶段状态

> **状态阅读规则：** 文档前部保留既有滚动波次的历史模块记录；同一能力若同时出现“已实现”和“未接入”，分别指模块 producer 与产品 caller。当前 S1 的权威拆分、证据等级和阻断条件见文末 **S1-A04 阶段账本**；该账本不把模块证据升级为产品完成。

**当前阶段：** 六阶段代码冻结候选；整项重构仍未完成。  
**已确认基线：** `docs/RUST-REFACTOR-BASELINE.md`；既有 29 单元见 `docs/RUST-REFACTOR-WORK-UNITS.md`，细化到 74 个单负责人工作单元见 `docs/RUST-REFACTOR-63-AGENT-PLAN.md`。

> **当前权威账本（2026-12-25）**：以下“六阶段收口账本”覆盖本轮 S1–S6 实际改动和静态证据；本文更早的滚动波次记录保留作历史，不得用其中的旧状态覆盖本节。六阶段代码已进入统一门禁前的冻结候选，尚未宣布 Rust 迁移完成，也未退役 React/Electron。

**当前持续执行批次：** 用户已授权把整项 Rust 迁移持续推进到完成。本次滚动波次聚焦备份恢复规则、本地 metadata 证据、已有下载/搜索/播放纯逻辑验收和 parser 对照；这不是整项项目完成确认。Rust 21 个页面、在线服务/登录、音频播放、下载传输、LX runtime 和桌面系统调用链仍有关键未完成项。

## 协作分工

此前一轮已组织 25 个子代理：8 个实现单元负责人和 17 个独立只读评审者。`docs/RUST-REFACTOR-WORK-UNITS.md` 定义早期的 29 个较粗模块边界；`docs/RUST-REFACTOR-63-AGENT-PLAN.md` 现细化为 74 个工作单元。两份文档分别记录不同粒度，不表示当前已有 74 项全部启动或完成。本节保留既有批次的实现与评审记录；当前工作单元边界与验收以计划表为准。

本轮已写入的实现结果：#12/#14 seek 规则及对应测试；#18 metadata 的 WAV、ID3、USLT fallback；backup builder、模块接线及测试；#47 `to_persisted` envelope 测试；#52 root 顺序/所有权修正；#42 配置测试及后续 Rust 备份数据/WebDAV service composition；#44 native WebSocket runtime（auth/bootstrap/heartbeat/latest pending）、bootstrap race 与 handshake 阻塞修复。#44 已获独立 fresh review PASS。最终仅另调整本地扫描 collator 的 `cfg(not wasm32)` 并将 ICU 依赖移到 native target，未改变原生扫描行为。上述代码结果不代表整项迁移完成。

本阶段已集成的实现负责人工作：

- 共享序列化模型：歌曲/平台/LX 元数据、播放与音效状态、本地文件元数据请求及标签字段；另有专辑、歌单、搜索、榜单推荐、歌词评论、用户库、API 响应和统计 DTO。
- 播放纯规则：歌曲身份及 URL、本地路径到 `file:` URL 的转换规则。
- 歌词规则：LRC、KRC、QRC/XML wrapper、YRC 解析，时间戳/逐词时间、标签、翻译/罗马音对齐规则。
- TTML 纯解析：新增 `src/lyrics/ttml.rs`，迁移时间单位、namespace 属性、agent 对齐、逐词与背景歌词、duration 和无效 XML 结果；`tests/ttml_lyrics.rs` 有 5 项定向测试。TTML parser 尚未接入播放器/UI，端到端歌词呈现仍未验收。
- 本地曲库规则：扫描目录规范化及按本地路径替换歌曲。
- 规则/路由纯逻辑：dislike rule 解析、规范化、匹配与过滤；在线歌单 browse path；队列来源标签；跨平台搜索结果交错顺序。
- 备份选择：备份项 JSON 名称、默认选择、显式空选择、去重和未知项过滤。
- WebDAV 协议规则：目录名规范化/旧目录迁移、Basic Auth headers 和操作状态错误映射。
- 桌面 JSON 文档存储增量：`<home>/.sollin/store/<name>.json`、文档名规则、缓存/待写/立即写入/批量读取/删除/flush、Zustand envelope 规范化和旧/新 envelope 合并。
- WebDAV 备份 service composition：新增从 `WebDavBackupPayload` 经 builder/JSON 上传，以及从远端下载后经 JSON parse 归一化的调用；本地 HTTP fixture 覆盖 MKCOL、PUT、PROPFIND、GET、DELETE 的单文件完整远端循环。它尚未接入 Rust 桌面/UI 调用链，也不执行在线用户状态、Netease cookie 或 LX source 的应用级恢复。
- 备份恢复规则：新增恢复可选项与 backup `includedItems` 求交、空选择错误，以及按选择汇总恢复数量；8 项定向测试通过。cookie 账户恢复及 LX 运行时消费依赖尚不存在的 Rust auth/LX service，未构造虚假调用者。
- 下载 finalizer 错误路径：测试确认临时音频文件缺失时返回错误且不产生目标音频文件；定向测试 3 项通过。HTTP 下载、进度与取消仍无 Rust 生产 transport/caller。
- 本地 metadata：新增真实 MP3 容器内 APE 自定义歌词字段测试，覆盖主歌词、translation、romanized、word-timed 四类数据。Xiph 当前有实现但缺合法 fixture 环境；Apple freeform 与 ASF 描述符超出 Lofty 0.26 当前可用 tag API。
- ID3v2 word-timed lyric storage：补齐绝对毫秒 `SYLT` 写入/读取；保留原始 `LYRICS_WORD_TIMED` TXXX 和 USLT，TXXX 缺失时按匹配描述符从 SYLT 恢复。真实 MP3 fixture 验证 frame timing、raw text、普通歌词与 fallback，metadata 定向测试 6/6 通过。
- 本地音乐状态契约：`LocalMusicState` 使用旧 `local-music` partialize 形状进行 camelCase JSON persistence，仅保留 folders/songs/lastScannedAt/tagPriority；rehydrate 时瞬态 scan 字段归默认。完成扫描目录列表按旧 store 排序，replace song 遵从旧 spread+existing URL precedence。定向测试 8/8 通过；state 仍没有应用调用者。
- 搜索、队列规则核对：对照旧实现未发现可确认的纯规则差异；搜索 interleave 定向测试 7 项、队列定向测试 7 项通过。服务/API/UI 调用链仍未迁入 Rust。
- 音乐 API 共享传输：新增 native-only `src/music_api/http.rs` 请求模型与 GET/POST/PUT/PATCH/DELETE 支持，提供 query/header/body、bytes/text/JSON 响应；状态码和传输/解析错误分别映射为现有 `AppError`。本地 TCP fixture 2/2 通过，WASM crate check 通过。当前有网易云歌词 provider 与 EAPI 加解密子集；五平台完整搜索/详情 provider、其他平台歌词 provider 和网易云登录/账号操作尚未接入，HTTP 也尚未提供 Web provider 调用链。
- UI foundation：Dioxus Desktop/Web crate 配置、21 条旧 `App.tsx` route 对应、应用路由壳与 Outlet。
- 错误 foundation：加入 Rust `AppError` 类别和 `AppResult<T>`，后续服务可在真实边界使用。

### 本轮 31 个子代理分工

| Agent task name | 读/写边界 | 验收/交付点 | 状态 |
| --- | --- | --- | --- |
| `playback_engine` | 写 `src/playback/engine.rs` 与专属测试 | seek 与 event 竞态对照 | 完成 |
| `audio_effects` | 只读旧效果代码；不写 Rust 文件 | 报告旧效果顺序及缺少 PCM/backend 的阻塞 | 未实现；阻塞已记录 |
| `metadata_io` | 写 `src/local_music/metadata.rs`、`tests/local_metadata.rs` | WAV/ID3 USLT 优先级 fixture | 完成；ASF/MP4 行为仍有缺口 |
| `backup_export` | 写 `src/backup/build.rs`、`src/backup.rs` 的模块注册及测试 | selection、schema、timestamp、summary | 完成；全量测试通过 |
| `backup_restore` | 只读 `restore.rs` 与旧 restore strategy；不写目标文件 | 确认 app-state/cookie/LX E2E 缺口 | 未接入；缺口已记录 |
| `webdav_integration` | 写 `src/backup/webdav.rs` 与专属配置测试 | 默认目录和配置 roundtrip | 远端数据循环已由 service 组合测试覆盖；桌面调用链和应用状态恢复仍未接入 |
| `lan_runtime` | 写 `src/sync/runtime.rs`、`sync/mod.rs` 和必要 native Cargo deps | auth/bootstrap/latest pending/ping/reconnect/cancel/stalled handshake | 完成；9 项 runtime 测试、独立 review PASS |
| `lx_library` | 只读旧 LX store；不写 Rust 目标文件 | 列 add/import/switch/remove/backup 规则 | Rust 模块缺失；规则已列 |
| `lx_bridge` | 只读旧 LX iframe/bridge；不写 Rust 目标文件 | 列 RPC/security/lifecycle/fresh fixture 验收 | Rust bridge 缺失；验收点已列 |
| `settings_state` | 写 `src/settings/source_switch.rs` 与专属测试 | Zustand envelope 和 legacy raw roundtrip | 完成 |
| `shared_components` | 只读旧 CoverImage/ExpandableSearch/Tooltip/Toast；不写 Rust 目标文件 | 记录组件 contract | Rust 组件路径缺失 |
| `player_ui` | 只读旧 player controls；不写 Rust 目标文件 | 记录交互及 Rust playback caller 缺口 | UI/caller 缺失 |
| `lyrics_ui` | 只读旧歌词 UI；不写 Rust 目标文件 | 核对 LRC/AMLL/Mineradio/TTML 调用入口 | Rust UI caller 缺失 |
| `comments_ui` | 只读评论 UI/旧服务；不写 Rust 目标文件 | 分开审查歌曲评论与 Netease resource 评论 contract | Rust UI/providers 缺失 |
| `search_page` | 只读旧搜索实现；不写 Rust 目标文件 | 核对搜索、交错、分页、历史、导航行为 | Rust page/service 缺失 |
| `library_page` | 只读旧 library/favorites/recent；不写 Rust 目标文件 | 核对页面交互 | Rust UI 接线缺失 |
| `home_page` | 只读旧首页与 Netease 首页；不写 Rust 目标文件 | 保留首页和登录后 Netease 首页两个 contract | Rust 页面缺失 |
| `settings_page` | 只读旧设置入口；不写 Rust 目标文件 | 核对 19 个设置入口、字段和 persistence | Rust settings UI 缺失 |
| `desktop_sys` | 只读旧桌面系统能力；不写 Rust 目标文件 | 核对窗口/media session/tray/hotkey/platform contract | Rust desktop 层缺失 |
| `coverage_gate` | 只读 coverage 配置/脚本；不写 Rust 目标文件 | 核对 100% 四维门槛与执行工具 | 无 Rust coverage command |
| `download_transport` | 只读旧下载 transport；不写 Rust 目标文件 | 核对 HTTP progress/cancel/temp/error contract | Rust 仅有状态与文件产物 |
| `download_boundary` | 写 `tests/download_files.rs`，生产代码只读 | 对照已有文件 finalize 边界并补明确错误路径 | 增加 missing temp 不产出目标文件测试；3/3 通过；HTTP/进度/取消缺 service caller |
| `backup_restore_rules` | 写 `src/backup/restore.rs`、`tests/backup_restore.rs` | selection 与 includedItems 交集、错误和计数对照旧 restore | 完成；8/8 定向测试通过；账户/LX执行留待真实 services |
| `local_audio_formats` | 写 `tests/local_metadata.rs`，读取对应元数据代码 | APE 容器自定义歌词真实 fixture；记录其余容器能力边界 | APE fixture 测试通过；Apple/ASF 无当前 Lofty API，Xiph fixture 未建 |
| `local_audio_formats` | 写 `src/local_music/metadata.rs`、`tests/local_metadata.rs` | ID3v2 word timed legacy SYLT 与 TXXX roundtrip/fallback | 完成；MP3 fixture 定向 tests 6/6 通过 |
| `local_music_state_parity` | 写 `src/local_music/state.rs`、`tests/local_music_state.rs` | 序列化白名单、瞬态字段 rehydrate、folder display order、replace URL contract | 完成；定向 tests 8/8 通过；UI/app 接线仍缺 |
| `search_rules_audit` | 写范围 `src/domain/search.rs`、`tests/search_interleave.rs` | 只修可确认分页/交错偏差 | 未发现规则偏差；7/7 定向测试通过，未改生产实现 |
| `playback_rules` | 写范围 `src/playback/queue.rs`、`tests/playback_queue.rs` | 对照旧 sequence/loop/current selection 语义 | 未发现规则偏差；7/7 定向测试通过；无播放 runtime 验收 |
| `backup_parse_parity` | 只读 Rust backup parser 对照旧 TS | 核对 envelope/三态/summary/raw lists/schema | 常规输入一致；超大 `schemaVersion` 有低优先级 JS number 与 Rust i64 上限差异 |
| `lyrics_parser_parity` | 只读歌词纯解析器对照 | 确认格式输出差异与实际调用链分开 | 未确认正常输入差异；撤销缺失 TTML `end` 的误报；provider/UI 仍调用 TS |
| `local_store_review` | 只读 local music state/callers | 对照旧 store 转移及产品接线 | 发现状态孤立、持久化/UI/scan callers 缺失；状态更换歌曲回退字段和 TS 不同，目录列表排序也待决 |
| `metadata_contract` | 只读旧/新 metadata 审查 | 列出确凿 tag 格式/优先级/写入差异 | Apple/ASF 自定义歌词、SYLT、主歌词及 artist fallback 仍有差异或未验收 |
| `coverage_research` | 只读 coverage tool/CI/threshold | 核对四维阈值和可运行命令 | 无 coverage 工具；JSON `statements=100` 无标准可直接等价的 Rust native 指标 |
| `music_http_foundation` | 写 `src/music_api/http.rs`、`mod.rs` 和 `src/lib.rs` 模块注册 | 建立 native provider 可复用 HTTP contract，独立于 wasm | 完成；本地 TCP tests 2/2，WASM lib check 通过；业务 provider consumers 尚待接入 |
| `local_music_state_parity` | 写 `src/local_music/state.rs`、`tests/local_music_state.rs` | 对照旧 state persistence、folder normalization 和 replaceSong 行为 | 执行中；不拥有 scan runner，也不覆盖 UI/store 调用接线 |
| `netease_provider` | 写网易云 auth/crypto/provider 新文件与自身 module/Cargo 注册 | 对照旧 weapi/eapi、cookie 和网易云歌词请求，真实 JSON/crypto fixture，无外网依赖 | 仅 EAPI 加密与歌词 provider 已落地；二维码/Cookie 登录、账户服务和登录后 API 未落地，当前状态为未完成 |
| `api_kugou` | 只读旧酷狗 API/歌词；不写 Rust 目标文件 | 核对签名与 KRC 流程 | Rust provider/crypto/HTTP 层缺失 |
| `api_qq` | 只读旧 QQ API/歌词；不写 Rust 目标文件 | 核对 QRC 与 legacy LRC | Rust provider/shared HTTP/crypto 缺失 |
| `api_netease` | 只读旧网易云 API/认证；不写 Rust 目标文件 | 核对 weapi/eapi 与歌词映射 | Rust API/auth contract 缺失 |
| `api_platform_pair` | 只读旧 Kuwo/Migu API；不写 Rust 目标文件 | 核对 decode/encoding/crypto 协议 | provider、GB18030 和 decompress 实现缺失 |
| `api_crypto` | 只读 crypto 归属/依赖/fixture；不写 Rust 目标文件 | 报告 provider overlap，待 owner 稳定后再实现 | 只读审计；实现未开始 |
| `dto_contract_audit` | 只读 Electron preload、TS 与 Rust DTO；不写目标文件 | 报告 dataSync/meta/backup 公开边界差异 | 只读审计已交付 |
| `local_scan_audit` | 写 `src/local_music/scan.rs`、`tests/local_scan.rs` | TDD 修 root 顺序/重叠 ownership 与歌曲 zh-CN 排序 | 完成 |
| `ui_contract_map` | 只读旧 App 与新 Router；不写 Rust 目标文件 | 对照 21 条 path、query、navigation | path mapping 一致；页面壳仍空 |
| `migration_inventory` | 写本状态文档与 63 单元计划文档 | 修正计划标题、29/63 关系、重复边界及动态状态 | 完成 |
| `build_contract_audit` | 只读 Rust CI/build/package/platform 与 LAN 候选；不写目标文件 | 审查构建/平台 contract 并评审 runtime 候选 | 独立最终 runtime review PASS，无 critical/major |

先前集成的扫描、DTO、备份规则和 WebDAV 配置工作仍按其既有证据记录；本轮代码结果不代表相关端到端业务已接入，也不代表整项迁移完成。63 单元表继续作为模块边界与验收清单，不逐行重写本轮调度记录。

独立评审发现的主要协作缺口均已落实到分工文件：工作单元拆分了在线歌词 provider 与解析；设置、更新提醒、评论和跨页组件各有明确 owner；将 hidden LX runtime 调整为 Dioxus WebView 内 sandbox iframe，避免与 Dioxus/Tao 再建并行 UI event loop；coverage runner 由 #72 独占，#51 只拥有 build workflow；所有页面 owner 依赖共享组件与稳定 route contract。WebDAV 已有协议实现及配置存取/操作转发 facade，但备份 build/parse/restore 与远端操作尚未串成端到端应用流程；LX 来源管理/运行时及全量 UI 也尚无等价实现。这些仍是迁移待办，不被 foundation 构建通过替代。

## 本阶段验证

本轮最终验证状态：

- `cargo test --offline --manifest-path Cargo.toml`：在 bootstrap race 与 handshake 修复后全量通过。
- `cargo fmt --manifest-path Cargo.toml --check`：通过。
- `cargo clippy --manifest-path Cargo.toml --all-targets --features desktop -- -D warnings`：通过。
- `cargo check --manifest-path Cargo.toml --no-default-features --features web --target wasm32-unknown-unknown`：通过；将 ICU 依赖移到 native target 后，WASM check 不再报告 unused ICU warnings。
- 本次备份/WebDAV 里程碑：`cargo test --offline --manifest-path Cargo.toml` 全量通过（包括 service 测试中的 MKCOL→PUT→PROPFIND→GET→DELETE 远端数据循环）。该证据不覆盖桌面调用链或用户状态恢复。
- 新滚动波次的定向验证：restore 8/8、download files 3/3、search rules 7/7、playback queue 7/7；APE metadata fixture 定向测试通过。代理工作完成后仍需在集成候选上统一重跑全量检查。
- runtime 独立最终评审 PASS，无 critical/major finding。

这些结果验证了本轮 Rust 测试、Desktop Clippy 目标和 Web/WASM check；不证明各业务页面或所有旧功能已迁移。Dioxus 路由现在挂载 Outlet，但每个 route component 仍是结构节点而不是迁移后的功能页面。`.coverage-thresholds.json` 设定四维 100% 门槛，但当前还没有 Rust coverage 命令，最终覆盖门禁未通过验收。

## 仍需完成的关键迁移

- **产品行为：** 当前 Dioxus 21 个路由有结构挂载点，实际页面和交互仍未迁移；`src/playback/engine.rs` 是事件状态模型，不含真实播放/恢复运行时。尚未完成的包括在线 API/加密与登录、完整播放恢复、DSP、下载传输运行时、评论/provider 歌词、native WebSocket runtime 的上层 service/UI 接入、LX 音源实际执行、系统桌面集成、更新/公告和完整设置。
- **本地音乐：** Rust 已有 Lofty 标签读写、外置 LRC 优先级、ReplayGain、封面、递归扫描、损坏文件 fallback 和 `zh-CN` 排序；真实 fixture 覆盖 WAV/ID3v2。Xiph/APE 自定义字段尚未用对应格式 fixture 验收，Apple freeform/ASF 自定义歌词未实现。
- **本地音乐合同差异：** 新增 MP3/APE fixture 后，APE 自定义歌词有真实读回证据。Apple freeform/ASF 自定义字段仍无法由当前 Lofty 0.26 TagType/API 处理；ID3 word-timed 写入未生成 TS 旧实现使用的 SYLT；主歌词 descriptor/sync 排序、跨标签固定优先级和 `artists[]` artist fallback 尚未完整对照验证。当前 filesystem runner/state 也没有 app/持久化/UI 消费者。
- **下载/WebDAV：** 下载 native 产物阶段和 WebDAV 配置存取/操作转发 facade 已迁移。`WebDavBackupService` 现在组合备份 build/JSON serialization/upload 与 download/JSON parse，并通过本地 HTTP fixture 验证远端数据循环；但 Rust 侧尚无桌面调用边界，在线用户状态、Netease cookie、LX source 恢复尚未接入，因此应用级 restore 流程仍未完成。HTTP 下载传输/进度事件也仍未实现。本轮 service E2E 不是完整产品 E2E。
- **模型：** 主要 `src/types/index.ts`、`backup.ts`、`dataSync.ts` DTO 已迁入并通过 JSON fixture；仍需对照 Electron 公开 API 类型与全部 store/service 边界，确认无遗漏并补齐真正调用链。
- **歌词：** LRC/KRC/QRC/YRC、TTML 解析及 AMLL/Mineradio 数据转换已迁入；所有解析/转换仍待播放器/UI 调用。网易云歌词 provider/EAPI 已迁入，其他四个平台的歌词请求与 provider，以及 QQ QRC 解密尚未迁移。
- **覆盖门禁：** `.coverage-thresholds.json` 要求 lines/branches/functions/statements 四项 100%，但 `package.json` 没有 test script，Cargo/CI 没有 coverage runner；本机没有 cargo-llvm-cov、tarpaulin、grcov 或 llvm-cov。cargo-llvm-cov 可提供 lines/branches/functions/regions，但 regions 不可冒充 statements；要满足原始门槛需先明确 statements 的 Rust 语义和可靠的阻断执行器。
- **本地音乐差异尚未闭合：** 只读对照发现 TS artist 会在主 artist 缺失时连接 `artists[]`，Rust 直接回退 album artist；TS 与 Rust 对 ID3 lyric descriptor/synchronized lyric 排序、多个 tag 类型查找顺序和 SYLT 写入行为不同。对应真实 mixed-format fixtures 尚未齐备。不能用新增 APE fixture 将 WAV、MP3 证据外推为 Xiph、Apple 或 ASF 全格式等价。
- **可视验收：** 本轮 Desktop Clippy 目标通过，但业务页面尚未走通。`src/ui/app.rs` 的 21 个路由仍渲染空结构节点，且尚无 `src/ui/pages/` 或共享/播放器组件，因此没有可用于确认布局/交互等价的完整渲染验收。
- **LX：** 基线将用户脚本放入 sandbox iframe；Rust 侧 LX 来源管理和 Rust↔WebView bridge 尚未实现，也没有真实插件 fixture 验证。
- **发布范围：** Linux Desktop 与 Web 编译已验证；Windows/macOS 平台专属窗口/媒体/打包和本机真实 Web 运行仍需相应环境验证。

## 本轮补充实现（持续推进批次）

以下模块已在现有 Rust 工程中实现并通过 `cargo test`（174 项 lib 测试 + 集成测试）、`cargo fmt --check`、`cargo clippy --all-targets --features desktop -- -D warnings` 与 `cargo check --no-default-features --features web --target wasm32-unknown-unknown`：

- **播放效果与输出设备（#15/#71）**：`playback/effects.rs`（EQ 预设、混响预设、响度目标钳制、ReplayGain 线性增益、EffectsController 实现 `PlaybackEffectAttachment`）；`playback/output_device.rs`（设备切换状态机、失败保留旧设备、DOMException 名映射、测试音）。
- **播放编排（#64 上层）**：`playback/orchestrator.rs` 将 `PlaybackRuntime` 与 URL 解析、findMusic/LX 候选、粘性源、URL 缓存、不喜欢过滤、队列耗尽串成 `play_song`；`playback/effects.rs` 的控制器接入效果生命周期。
- **下载传输与任务服务（#65）**：`download/transport.rs`（reqwest 流式下载、临时 `<taskId>.download`、节流进度、取消令牌、失败清理）；`download/service.rs`（任务状态迁移、取消句柄、移除/清理、调用 `files::finalize_song_download`）；`download/state.rs` 增加规则与目标目录解析。
- **备份应用接线（#66）**：`backup/service.rs`（真实 user/auth/LX 状态 → schema v1；离线 JSON 导出/导入；WebDAV 上传/下载恢复；选择性恢复与原子校验；Netease cookie 校验结果映射）。
- **LAN 同步编排（#67）**：`sync/service.rs`（快照构建、推送、远端应用、revision/sourceId 去回环、同源/不变/过期快照忽略、收藏冲突合并、`dislikeRules` 往返、source-switch 快照转换、信任设备）；native `RuntimeHandle` 与 wasm `BrowserRuntimeHandle` 实现 `SyncTransport`。
- **Web 存储适配（#68）**：`local_storage_web.rs`（legacy localStorage key 迁移、Zustand envelope 解析、失败保留旧 key、幂等）。
- **更新/公告/分析/在线歌单（#69）**：`services/{updates,announcements,analytics,online_playlists}.rs`（版本比较与资产选择、公告指纹过滤与分页窗口、本地 analytics、12 小时刷新窗口、在线歌单去重/转换/自动更新状态）。
- **平台搜索与 WASM 边界（#70 部分）**：`music_api/providers.rs` 提供五平台 `SearchProvider` 实现（歌曲搜索；四平台专辑搜索与 QQ 专辑详情；不支持项显式报错）；`music_api/netease.rs` 实现匿名 EAPI 会话与搜索；`music_api/http.rs` 在 native 使用 reqwest、在 wasm 使用浏览器 `gloo-net` fetch；歌词 provider 模块取消 native-only 门控；`sync/browser_runtime.rs` 提供浏览器 WebSocket 客户端同步运行时。
- **LX sandbox bridge 契约（#46）**：`lx_source/bridge.rs`（脚本元数据解析、`musicUrl` 请求/结果归一化、更新提醒解析、sandbox iframe 文档生成与 `LxSandboxHost` 边界）。
- **设置/功能状态（#47）**：`settings/feature_store.rs`（dislikeRules/searchHistory 及旧 `feature` 持久化 envelope；`UiSettingsState` 默认值与旧 `ui` envelope）。
- **用户曲库（#19/#57）**：`library.rs` 增加 online playlists 状态与操作（upsert/remove/autoUpdate/syncStatus/跨分区移动/分区排序）。
- **统一歌词/评论调度**：`lyrics/service.rs`（本地内嵌歌词、五平台歌词/评论分发、LRC 展平、空结果降级）。
- **缓存运行时接线（#73/#74）**：`CacheService` 实现 `SearchCache` 并接入 `OnlineSearchService` 缓存命中测试；`CacheService`/`AudioCache` 增加 `cache-settings`/`audio-cache-settings` 文档互转与大小格式化。
- **UI 状态骨架（#48/#50 部分）**：`ui/state.rs` 共享 `AppState`，Shell 增加侧边栏/底部播放器，收藏/最近/本地/歌单等页面消费共享状态渲染已有数据；`PageStatus` 由页面加载/错误/内容标志计算。

上述结果为模块级自动测试与静态检查证据；真实 Dioxus 页面交互、桌面托盘/快捷键/媒体控制、LX 脚本实际在 WebView sandbox 执行、Rust 覆盖门禁（#72）以及 Windows/macOS 原生行为仍未验收，不代表整项迁移完成。

## 本轮补充实现（桌面/系统与页面状态批次）

以下模块在现有 Rust 工程中实现并通过 `cargo test --offline --no-fail-fast`（**252 项 lib 测试 + 全部集成测试，共 542 项通过**）、`cargo fmt --check`、`cargo clippy --offline --all-targets --features desktop -- -D warnings` 与 `cargo check --offline --no-default-features --features web --target wasm32-unknown-unknown`：

- **桌面/Web 系统能力契约（#51）**：`desktop/mod.rs` 实现窗口状态持久化（bounds/最大化/置顶/透明度，兼容 `{data:{data:{...}}}` 旧信封）、关闭决策（Windows 原生关闭退出、macOS 显示对话框、标题栏按 closeBehavior）、迷你模式居中/恢复与最大化状态、`WindowCommand` 原生 tao 适配、`SystemCapabilities`、`GlobalShortcutConfig` 读写与显示格式化、键盘事件转 accelerator、Electron accelerator 到 `global-hotkey` 字符串映射、托盘菜单项、`DirectoryPicker` 抽象（native 使用 `rfd`，Web 返回 `CapabilityUnavailable::Unsupported`）。`Cargo.toml` 为 native 目标加入 `rfd` 与 `global-hotkey`。
- **播放会话控制器（#64）**：`playback/session.rs` 将 `PlaybackRuntime`/`PlaybackOrchestrator` 上层状态化：播放/暂停、队列插入/删除/清空、Fisher-Yates 洗牌并保持当前曲在首位、播放模式循环（顺序→循环→单曲→随机）、单曲与队列末尾语义、随机不重复遍历与随机上一首历史、音量/静音、seek 钳制、睡眠定时器（倒计时到期暂停并发出 notice、当前曲结束停止）、引擎事件与音效更新，以及 `SessionEffect` 宿主效果、`MediaCommand`、`MediaMetadata` 和持久化快照互转。
- **播放源切换弹窗状态（#64）**：`playback/source_switch.rs` 实现 `SourceSwitchPopoverState`、候选选择→粘性源候选、拒绝自动换源→清除粘性、`SourceSwitchInfo` 徽标数据。
- **播放器持久化状态**：`model/player.rs` 增加 `PersistedPlayerState`（卷量/静音/模式/音质/preload 上限 3/自动换源/音效归一化/输出设备/队列与当前曲去 URL）、`PlayMode::next/label`。
- **本地/下载/Auth 持久化**：`download/state.rs` 增加 `from_document/to_document`（文件名规则净化、历史 100 条倒序截断）；`model/netease_auth.rs` 新增 `NeteaseAuthDocumentState`（登录态、cookie 空白归一化、喜欢 ID 去重、每日推荐/用户歌单缓存、登录/登出/更新）；`library.rs` 增加 `UserLibraryState::from_document/to_document`（含 `favoriteSyncChanges`、`playlistSectionOrder` 过滤）；`local_music/state.rs` 增加持久化文档互转；`LxSourceLibrary` 派生 `PartialEq`。
- **启动水合（#48 启动 contract）**：`services/hydration.rs` 新增 `HydratedAppState`、`DocumentSource` 抽象、`NativeDocumentSource`（`JsonDocumentStore` + 旧数据导入）、`MemoryDocumentSource`、wasm `WebDocumentSource`（localStorage + legacy key 迁移）；读取 `ui/feature/source-switch/download/auth/player/user/local-music/lx-source-config/window-state` 并为非对象文档记录 `document_errors`。
- **启动网络/分析编排**：`services/startup.rs` 实现并行更新/公告检查的容错 `StartupCheck`、`StartupAnalytics`（通过 `AnalyticsDocumentStore` 读写 `sollin-analytics`）；`services/online_playlist_refresh.rs` 实现 12 小时周期在线歌单刷新、失败保留 `lastSyncedAt` 并写入 `lastSyncError`、刷新结果保持歌单身份。
- **歌词播放与桌面歌词（#07 上层）**：`lyrics/playback.rs` 实现当前行定位、翻译/罗马音对齐行、逐词 played/active/pending 分块、`DesktopLyricsSettings` 归一化（颜色、范围、对齐）、`DesktopLyricsPayload`/`DesktopLyricsSong`、桌面歌词窗口状态机（显示/锁定/鼠标穿透/置顶命令）、`DesktopLyricsController`（歌曲歌词解析、定时同步、当前行与词块、可见性）。
- **LX sandbox 运行时（#46）**：`lx_source/sandbox_runtime.rs` 实现单 WebView 内的 sandbox iframe 引导脚本（`sandbox="allow-scripts"`，无 `allow-same-origin`、`srcdoc` 注入）、脚本 prelude（`lx.on/send/request`）、请求排队/派发/响应/超时/取消状态机、`inited`/`init-error`/`update-alert` 消息处理、更新提醒写入 `LxSourceLibrary`、`SandboxController` 与源切换同步及清理、`ReadySandboxHost` 桥接与 `SandboxJsSink` 抽象。
- **UI 状态与页面控制器**：`ui/state.rs` 扩展共享 `AppState`（hydrated 构造、download/auth/lx/player 会话、`player_state` 快照、设置/关闭弹窗标志、文档错误）、`PlayerBar` 接入会话播放/上一首/下一首/模式切换；`ui/services.rs` 提供缓存/下载服务上下文；`ui/pages/search_state.rs` 实现搜索分类/平台过滤、聚合交错、分页追加、屏蔽规则过滤、歌曲/专辑/歌单搜索控制器（注入 `SearchProvider` 与缓存）。

上述为模块级与控制器级自动测试及静态检查证据；真实 Dioxus 页面事件循环交互、原生窗口/托盘/快捷键实际注册与系统媒体控制、LX 脚本在真实 WebView 沙箱中的端到端执行、覆盖门禁（#72，本机仍缺四维 coverage 工具）以及 Windows/macOS 原生行为仍未验收。

## 下一步

按 `docs/RUST-REFACTOR-63-AGENT-PLAN.md` 继续：本地 filesystem scan runner、扫描候选规则和元数据读取已有实现及定向测试，后续应补齐与旧调用链/格式行为的验收（Xiph/APE 对应 fixture 尚缺；Apple freeform/ASF 自定义歌词未实现），而不是重复实现扫描器。其余优先完成备份导入/导出与 WebDAV 端到端应用集成、播放真实运行时/效果、下载 IO、LAN runtime 的上层 service/UI 接入，再完成五平台 API/认证、LX 来源管理与 sandbox bridge、桌面系统集成及 21 个实际页面/共享组件；随后实现 Rust 覆盖门禁，按旧功能流程逐项验收。只有所有核心行为有等价证据且四维覆盖达到项目 100% 门槛后，才进入旧 TypeScript/Electron 退役。

## 六阶段收口账本（2026-12-25，统一门禁前）

本轮按用户已确认的低磁盘策略完成 S1–S6 的源码、测试、fixture 和文档工作：阶段内只写测试与实现，不运行 Cargo；六阶段代码冻结后才统一执行一次编译/测试。`target` 已再次清理，当前不保留可重建编译产物。下面的状态只反映已经落地的代码与可核查的静态证据；没有把模块级测试设计写成产品级通过。

### 阶段结果与实际证据

| 阶段 | 当前状态 | 已落地内容 | 未完成 / 阻断 | 证据等级 |
| --- | --- | --- | --- | --- |
| **S1 契约、App 启动、存储、横向服务** | **部分完成** | `App` 已使用 native/Web hydration、服务注入、状态写回、启动 analytics/network diagnostics；窗口状态恢复与关闭捕获、Web migration diagnostics、桌面歌词子窗口已接入；同步 revision/journal/platform order 规则已修复；preload/store 契约审计已更新。 | 旧 Electron WebView profile/localforage/IndexedDB 尚无真实 extractor/fixture 输入；LAN runtime 尚无 App/UI/lx-music bridge caller；部分 cache/在线刷新/横向服务仍缺真实生命周期与目标环境验收。 | L1–L3（代码与 fixture）；真实 Desktop/Web 回环为 L4 阻断 |
| **S2 播放、LX、音频宿主** | **模块完成，产品阻断** | `AudioElement` 有序 effect/request gate、播放 session parity、实际 URL/quality 与 sticky source 规则、provider playback adapter、LX prelude/RPC 状态机、歌词 decoder fixture、效果/输出/睡眠策略已实现。 | 生产 `PlaybackSourceResolver` 仍缺 findMusic/LX host；真实 `<audio>`/WebAudio/Media Session、设备枚举与 `setSinkId`、计时器 UI/Toast、KuGou QRC 原生资源均未接入/验收。 | L1–L2；真实播放为 L4 阻断 |
| **S3 在线 API、搜索、网易云认证** | **部分完成** | provider 统一复用 QQ/Kuwo/KuGou/Migu low-level API；补齐详情/榜单/专辑路由、KuGou HTML `global.data` parser、QQ/Kuwo/KuGou fixtures；搜索详情移除伪造 ID/榜单，unsupported 状态可见；网易云 domain/DTO fixture 与认证错误边界已补。 | 网易云 Web Cookie/CORS、QR `Set-Cookie` 限制；网易云若干详情/MV/评论/云搜索 endpoint 缺失；真实网络与 WASM CORS 尚未验收。 | L1–L2；Desktop/Web 网络为 L4 外部阻断 |
| **S4 本地、下载、备份、曲库** | **部分完成** | `record_playback` 持久化成功后发布、扫描并发分配、MP4 codec 映射、backup restore 原子提交/Cookie seam/LX 回滚、下载 native URL/进度/取消/重试/文件夹显示、local metadata fixture 已补。 | 在线下载 resolver、歌词/封面解析 caller、真实 IPC/文件系统/转码与 macOS `afconvert` 未完成；WebDAV/备份真实权限与端到端应用回路未验收。 | L1–L3；真实文件/平台为 L4 阻断 |
| **S5 Dioxus 页面、歌词评论、设置、桌面交互** | **部分完成** | Shared `SongRow`/`PlayerActionScope`、PlayerBar 真实 action contract、Netease 伪播放回调移除、评论点赞无 handler 时只读、桌面歌词样式、Settings restore 接线、下载页面任务状态与“在文件夹中显示”、Sidebar Settings 入口已落地。 | 多数 route 仍是壳；真实播放 handler、登录/歌单编辑/创建导入歌单、本地标签编辑、评论写入、托盘/全局快捷键/媒体会话仍未闭环；真实 WebView/平台手测未完成。 | L1–L2；产品页面为 L3/L4 阻断 |
| **S6 集成、覆盖、发布准备** | **代码完成，门禁待执行** | coverage contract/runner/fixture、acceptance matrix、retirement checklist、release build/web server/CI 脚本已更新；`rust-coverage-gate.sh --self-test`、shell/Python/JSON/TOML 静态检查已通过；Rust 全量格式检查已通过。 | 未运行当前候选的 Cargo test/check/clippy/build；`cargo-llvm-cov`/`grcov` 不可用，真实四维 coverage 阻断；`wasm-bindgen 0.2.130` 不在 PATH；Windows/macOS、真实 WebView/媒体/旧 profile 验收未完成。 | L1–L2；最终门禁目标 L5 尚未达到 |

### 当前统一门禁前检查

- `target`：已删除；只保留源码、配置、测试、fixture、文档与脚本。
- `rustfmt --edition 2024 --check $(find rust/src rust/tests -name '*.rs' -print)`：通过。
- `bash scripts/rust-coverage-gate.sh --self-test`：通过（实际 coverage runner 因工具不可用仍阻断）。
- shell/Python/JSON/TOML 静态检查：通过；本轮未运行任何当前候选的 Cargo 命令。
- `s1_ui_integrator` 曾误触发一次 `cargo check`；在编译 `ring` 时因 `/tmp` 配额不足中止，未到代码诊断，之后已停止 Cargo 并再次清理 `target`。该失败不作为当前候选的编译证据；最终门禁仍按统一批次执行。
- 统一门禁必须按 `docs/RUST-REFACTOR-REQUIREMENTS.md §7.3` 顺序执行；失败按命令日志归 owner 修复，公共契约/App/registry/Cargo/coverage/发布脚本修复后重跑完整候选批次，不删测试、不降阈值、不用 mock 代替真实能力。

### 仍然阻断最终验收的事项

1. 当前候选尚无 Cargo 编译/测试/clippy/WASM/release 证据；最终门禁运行前不能声称编译通过。
2. 生产 findMusic/LX resolver、在线下载 resolver、歌词/封面在线 caller、真实 `<audio>`/WebAudio/Media Session 尚未接入。
3. 网易云 Web 登录受同源 credentialed CORS proxy 与 QR Cookie 暴露限制；部分 endpoint 不存在于当前 auth facade。
4. LAN App/UI/lx-music compatibility bridge、旧 Electron WebView profile/localforage/IndexedDB 提取仍缺真实输入与调用链。
5. 真实 Desktop/Web 路由、窗口/托盘/快捷键/文件权限/媒体设备、Windows/macOS runner 和 macOS `afconvert` 尚未完成平台验收。
6. 四维 coverage collector 与 `wasm-bindgen` 工具缺失；coverage gate 和 Web release packaging 不能写成通过。
7. React/Electron 仍是回滚/现行生产路径，G1–G9 退休门禁未通过。

**六阶段结论：代码已冻结候选，产品与最终门禁仍未完成。**

## S1-A04 阶段账本（2026-12-25 阶段零）

本节是 S1（工程契约、App 启动、存储、设置状态与横向服务）的迁移账本。**模块完成不等于产品接线完成：** 模块层最多说明 Rust producer、类型、规则、fixture 或测试设计存在；产品层还需要真实 `App` hydration、服务注入、写回、WebView/浏览器/文件系统/网络/设备调用和人工验收。阶段零遵循 `docs/RUST-REFACTOR-REQUIREMENTS.md` 的执行决策，只做源码、文档和 fixture 盘点，不运行 Cargo、coverage、Rust 构建或应用启动；因此本节不虚构 Cargo 测试数量或通过结果。

### S1 参与 owner、文件和接线状态

| 任务 / owner | 模块交付（L1–L2 范围） | 测试设计与 fixture | 产品接线（L3–L4）与 blocker |
| --- | --- | --- | --- |
| **S1-A01 `quality-coverage`** | 新增 `docs/coverage/RUST-COVERAGE-CONTRACT.md`，固定 LLVM lines/branches/functions 与独立 source-level statements 的语义、target/cfg、JSON/退出状态和 fail-closed 规则；未改 runner、threshold、CI、Cargo。 | 设计 `all-covered`、`lines-missing`、`branches-missing-arm`、`functions-missing`、`statements-missing` fixture 及 descriptor；`regions` 只能是诊断。阶段零只做工具可用性静态核对，未运行 coverage。 | `scripts/rust-coverage-gate.sh` 尚不存在。本机没有可用 `cargo-llvm-cov`、`llvm-cov`、`grcov` 或 `cargo-tarpaulin`，且 LLVM regions 不能冒充 statements。S6-03 需先提供可信 collector；在此之前四维门禁保持阻断。 |
| **S1-A02 `build-release`** | 规划的 `scripts/build-rust-release.sh`、Rust production entry、CI/package 和发布资产仍由该 owner 独占；本阶段没有可核验的入口切换交付。现有 `src/main.rs` 是独立 Dioxus launcher。 | 设计 Desktop binary、WASM/static bundle、Electron 回滚入口、Linux 启动和 Web static server 检查；阶段零未运行构建/启动。 | `electron/main.ts` 仍加载 React `dist`，`package.json` 仍以 `dist-electron/main.js` 为入口，electron-builder 未打包 Rust binary。旧入口不能退役；发布脚本和真实 Desktop/Web 启动仍阻断。 |
| **S1-A03 `contract-audit`** | 盘点 `src/model/**`、`local_storage.rs`、`backup/**`、`sync/**`、`download/**`、`local_music/**` 的 camelCase、Zustand envelope、backup/sync wire、download/metadata DTO。现有 producer 可被消费者引用，但 preload/store/service API 的完整逐边界矩阵尚未闭合。 | 目标为旧入口→字段/空值/排序/时间单位→保留/变更结论，配套 golden JSON round-trip；阶段零只做源文件/调用者静态盘点，未运行 Cargo。 | 尚无证据证明所有 Electron preload 公开 API 和 store/service caller 已迁入 Rust。模型/DTO fixture 不能替代 App 与页面调用链；需继续补 API 矩阵与真实消费者。 |
| **S1-A04 `migration-ledger`** | 本节为唯一状态账本变更；不写 Rust 生产代码、不改既有生产入口。 | 已读完整 STATUS、S1 需求/基线/工作单元/细化计划，盘点 `src/**`、`tests/**`、fixtures、`package.json`、`.coverage-thresholds.json`、当前工作树及各 owner 交付报告。 | 这是阶段记录，不是阶段通过；后续更新必须附实际 diff、静态检查和人工结果。 |
| **S1-B01a `legacy-storage`** | 新增 `src/ui/legacy_storage.rs`：只读 `LegacyStorageReader`、`LegacyStorageExport`/`LegacyDocumentPayload`、source/retry marker、可见错误和 `extract`/`extract_export`/`extract_json`。fixture：`tests/fixtures/legacy_storage/{empty,partial,corrupt,precedence}.json`。 | 空库、部分文档、损坏 localStorage/IndexedDB、优先级、读取失败保留成功文档并可重试、导出 JSON 解码失败。阶段零不运行 Cargo。 | 仅有提取契约；`ui/mod.rs` 未注册，尚无真实 Electron WebView/profile reader 或 `ui/app.rs` 调用。必须提供旧 origin/profile 或 export artifact，失败保留源数据并下次可重试。 |
| **S1-B01 `app-runtime`** | `src/services/hydration.rs` 提供 `DocumentSource`/错误类型、`HydratedAppState`、17 个文档名、raw document 保留、native/Web/memory source 和 legacy extraction consumer；`src/ui/state.rs` 提供 `AppState::from_hydrated`。 | inline hydration tests 设计完整文档、非 object 默认回退、坏 JSON/I/O 错误记录且不阻塞其他文档、legacy marker 失败；未做真实 WebView/`.lilt`/Web storage 运行。 | `NativeDocumentSource::import_legacy_extraction` 仍依赖调用者已提取数据；`App` 仍默认 `provide_app_state()`，未消费 hydration。需由 integrator 接 B01a、统一写回并保留错误可见性。 |
| **S1-B02a `storage-runtime`** | `src/local_storage.rs` 提供 `JsonDocumentStore` typed read/write、legacy envelope 归一化、pending write/delete、flush、immediate write、17 文档名、migration marker 和 `DocumentTransaction` staging/commit/rollback。 | `tests/local_storage.rs` 设计路径/旧 envelope 合并、pending 可见性、损坏 JSON 错误、写入/删除失败保留上一成功值和 retry、legacy import marker 只在完整成功后写入、17 文档 round-trip、transaction commit/rollback。阶段零不运行 Cargo。 | facade 尚无 App lifecycle caller；B02b、backup 和 legacy import 仍未形成真实持久化回环。失败时应保持旧文档和 pending retry，完成后才标记 migration。 |
| **S1-B02b `ui-integrator`** | 交付 `docs/S1-UI-INTEGRATION-NOTES.md`，固定 hydration→service injection→startup→sync→single writeback effect 顺序、native transaction 文档映射和 deterministic fixture 计划；未改 `src/ui/app.rs`。 | 设计 partial/corrupt/legacy retry/Web migration/writeback/cache/startup/sync fixtures；阶段零不运行 Cargo 或 Dioxus renderer。 | `App` 仍默认空状态，没有 typed write/flush、legacy completion marker、startup/LAN/cache caller。等待 producer contract、Web write sink、sync lifecycle facade 和真实 WebView bridge 后接线。 |
| **S1-B03 `settings-state`** | `src/settings/feature_store.rs` 扩展 `UiSettingsState` 全 uiStore partialize 字段（含 `mainWindowAlwaysOnTop`、current view、AMLL、背景等）；`src/settings/source_switch.rs` 保持独立 key、默认顺序和归一化。 | 新增 `tests/settings_state.rs`、`tests/fixtures/ui-settings-v9.json`，设计完整 envelope round-trip、camelCase/旧键、字体/AMLL range、未知字段和坏文档回退；source-switch tests 覆盖顺序/去重/边界。阶段零不运行 Cargo。 | 仅状态 contract；没有 Settings page、App hydration 或 writeback caller，真实保存/恢复和 Web/Desktop 能力范围未人工验收。 |
| **S1-B04 `cache-runtime`** | `src/cache_service.rs` 提供 API cache TTL/容量/命中/过期/错误统计及 `CacheRuntime`；`src/audio_cache.rs` 提供 serde key/record、native 原子 JSON storage 和 Web localStorage prefix storage；`src/local_storage_web.rs` 提供 key enumeration/migration；`ui/services.rs` 仍是基础 context helper。 | 设计 API hit/miss/expired、禁用、容量淘汰、读写错误、设置 round-trip、Native restart、Web target 隔离、legacy key migration/失败保留/幂等。阶段零仅记录 owner 的 rustfmt 静态检查，不运行 Cargo。 | `UiServices`/`App` 尚未注入 `CacheRuntime`，浏览器 IndexedDB/宿主路径和真实权限未验收；不能把内存命中或模块测试写成重启持久化完成。 |
| **S1-B05 `startup-services`** | 修改 `src/services/startup.rs`；`announcements.rs` 支持 Link header page window（最多十页）和 dismissal fingerprint；新增 `src/services/online_playlist_contract.rs`；analytics/startup wrappers 保持本地 `sollin-analytics`。未改 registry、`online_playlist_refresh.rs` 或 `ui/app.rs`。 | 新增 `tests/startup_services.rs` 与 `tests/fixtures/startup_services/{github_release,announcement_comments,analytics}.json`，设计 release asset、公告作者/fingerprint/分页、成功/失败隔离、analytics launch/play/search/feature、本地无上传、online refresh trait。阶段零不运行 Cargo，未访问外网。 | `App` 未调用 startup sequence/analytics，online concrete fetcher 仍由 S3-05 提供；dismissed announcement sink、hydration lifecycle 和失败可见反馈未接线。 |
| **S1-B06 `sync-runtime`** | 现有 `src/sync/{protocol,snapshot,merge,runtime,service,browser_runtime}.rs` 提供 wire DTO、snapshot/merge、native/browser runtime 和 service 规则。 | `tests/{data_sync_model,sync_protocol,sync_snapshot,sync_merge}.rs` 与 inline runtime/service tests 设计 wire literal/未知字段、同源/无变化/过期 revision、收藏合并、去回环、取消/断线、设备信任和排除字段。阶段零不运行 Cargo。 | 没有 App caller/UI、hydration 后 400ms push、状态应用、配置持久化或 lx-music 兼容桥。Web 必须明确 unavailable，不能静默启用 LAN；需人工验证不传文件、Cookie、播放 URL。 |

### S1 模块结果（不等于产品结果）

当前可以作为后续 consumer 输入的模块 producer：文档/DTO envelope 归一化与 typed storage facade；legacy storage extraction contract 与 fixture；Feature/UI/source-switch 状态；API/audio cache policy 与 platform storage adapters；startup/update/announcement/analytics contract；online playlist refresh trait；LAN wire/snapshot/merge/runtime。上述只达到 L1–L2 证据范围，本阶段没有 Cargo 输出，不填写测试通过数量。

当前产品接线仍缺：

1. Rust production entry 仍不是 Electron/React 的替代入口；`App` 仍用默认空 `AppState`，未在 Router 前完成真实 hydration。
2. legacy WebView/profile 提取、17 文档 typed 写回、失败 retry 和 migration completion marker 尚未串成真实启动回环。
3. `UiServices`、native/Web cache、startup/analytics/online refresh、LAN runtime 尚未由唯一 integrator 在真实生命周期初始化；Web localStorage/IndexedDB 和 Native 权限路径未验收。
4. `global-shortcuts`、`toggle-source`、`webdav`、`cache-settings`、`audio-cache-settings`、`misc`、`analytics` 虽已列入 hydration/raw storage 名录，仍没有完整 typed App mutation/writeback caller。
5. 没有真实 Desktop/WebView、浏览器 CORS、文件权限、LAN 设备、系统窗口/媒体或 Windows/macOS 人工验收；fixture 不可替代这些动作。

### 阶段零实际检查、未运行命令与人工验收

**实际静态检查：** 读取完整状态/需求/基线/工作单元文档；盘点 owner 文件、Rust source/test/fixture、App 默认 provider、hydration reader、storage facade、cache/startup/sync producer；核对 `.coverage-thresholds.json`、`package.json` 和 coverage tool availability。各 owner 报告的静态检查为 `rustfmt --edition 2024 --check`（legacy-storage、storage-runtime、settings-state、cache-runtime、startup-services 的改动范围）、fixture 外层 JSON 的 `jq`/Python 解码检查（legacy-storage）和 `git diff --check`（ui-integrator notes）；这些仅是格式/文档检查，不是 Cargo 或产品验收。

**明确未运行：** `cargo test`、`cargo check`、`cargo fmt`、`cargo clippy`、`cargo build`、任何 coverage runner、`npm test`、Rust Desktop/Web 启动、Web static server、真实 Electron WebView、浏览器 storage、LAN、音频/系统设备及 Windows/macOS 手测均未在本阶段运行。因此不报告 Cargo 项目数量、通过率或构建通过结论。

**人工验收状态：** S1 尚无通过的产品级手测。待完成动作是：用真实旧 WebView origin/profile 或 export artifact 执行 B01a→B01→B02a 的空/部分/坏/读取失败和成功重启回环；由唯一 integrator 注入 AppState/UiServices、启动检查、LAN（Desktop only）和单一 writeback effect；分别验证 Web localStorage 迁移及明确本地目录/LAN 不支持反馈；再由 S6 执行统一 Desktop/Web 发布、21 route、WebView/LX、音频、窗口/托盘和 Windows/macOS 矩阵。

### 当前 blockers 与恢复条件

| blocker | 影响 | owner / 恢复条件 |
| --- | --- | --- |
| Rust source-level statements collector/四维 runner 不可用 | S1-A01、S6-03、最终 coverage gate | `quality-coverage`→S6-03；提供版本化 collector、真实 fixture 与 fail-closed runner，或按契约提交验收决策。 |
| 旧 Electron WebView profile/origin 与 localforage/IndexedDB 提取能力缺失 | S1-B01a/B01、旧本地曲库恢复 | `legacy-storage`→`ui-integrator`；提供真实 profile/export/bridge；失败保留源数据、记录错误、下次可重试。 |
| App hydration、typed writeback、service/lifecycle caller 未接线 | S1-B01/B02a/B02b/B04/B05/B06 | `ui-integrator`；消费 producer contracts，完成单一启动顺序、transaction 写回和重启回环。 |
| Rust production entry 仍为 Electron/React | S1-A02、最终发布 | `build-release`；完成离线发布脚本、Rust Desktop/Web 入口、回滚条件和真实启动检查。 |
| Native/Web cache adapter、IndexedDB/权限能力未验收 | S1-B04、重启缓存行为 | `cache-runtime`+`ui-integrator`；注入真实 runtime，验证读写失败/清理和平台边界。 |
| LAN 上层 service/UI、lx-music bridge 和 Web unavailable 反馈缺失 | S1-B06、同步产品行为 | `sync-runtime`+`ui-integrator`；接入 Desktop lifecycle，验证 400ms push、设备信任、状态应用和不传敏感字段；Web 显式不可用。 |
| 在线服务/CORS、WebView/媒体/系统权限、Windows/macOS 目标环境未验证 | 对应 provider、启动和桌面人工路径 | 对应 producer/`desktop-host`/`build-release`；用真实环境补验，外部失败只阻塞受影响项，不能用 mock 或其他平台替代。 |

**S1 阶段结论：未完成。** 当前交付是模块契约、规则、fixture 和接线设计；产品完成必须等真实 App 生命周期、持久化回环和目标平台验收证据。未来状态更新仍须保留“模块完成 ≠ 产品接线完成”，并只填写实际运行过的检查结果。
