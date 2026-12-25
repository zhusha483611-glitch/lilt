# Rust 重构 S6-01 全量验收矩阵

**用途：** S1–S5 冻结后执行的最终产品验收输入；本表定义动作、可观察结果、平台边界和失败恢复，不预填未运行的通过结论。
**依据：** [`功能流程文档.md`](./功能流程文档.md)、[`RUST-REFACTOR-REQUIREMENTS.md`](./RUST-REFACTOR-REQUIREMENTS.md)、旧 `src/App.tsx` 的 21 条路由，以及当前 `src/ui/app.rs` 的 Dioxus 路由和服务边界。
**当前状态：** 所有 route/modal/group 记录均待最终门禁；目标证据路径是待生成位置，不代表已存在证据。现有模块测试只能作为 L1–L3 背景，不能替代页面、WebView、真实平台或发布验收。

## 执行规则与证据格式

- 每条 route 在 Rust Desktop 和 Rust Web 都做直接 URL 打开与刷新恢复；另从应用内部入口导航一次。以旧 React `HashRouter` deep-link（例如 `#/search`）为输入，确认发布版 Web 对等路由能解析，并检查未知路径/缺少参数时的可理解回退。参数包含中文、空格和平台名时检查编码与解码。
- `D` 表示 Rust Dioxus Desktop，分别记录 Linux、Windows、macOS；`W` 表示 Rust WASM/Web 静态发布。Web 的 CORS/浏览器能力结果要按平台和 endpoint 逐项记录；Desktop 成功不能替代 Web 通过，也不能把某平台结果代填到另一平台。
- 线上服务可用真实平台或服务端认可的真实响应 fixture 验收。fixture 证明协议映射，不证明当前外网、账号或 CORS 可用。文件、持久化、备份和 LAN 使用真实旧格式样例；不能以成功 mock 代替调用链。
- 每个证据记录至少包括：Rust release/build 标识、源码 revision、OS/浏览器及目标、入口 URL、数据样例/fixture 标识、执行动作与结果、截图或日志（适用时）、错误恢复后的复测结果，以及未通过项 owner/resume condition。记录中的错误不得从报告中删去。
- `待生成：docs/evidence/s6/...` 是本项执行后的证据落点。执行时创建记录并将状态改成真实结果；没有记录时保持未验收。

状态字段：**待最终门禁**（当前默认）；执行后填写 **通过 / 失败 / 外部阻断 / 不适用**，附证据链接。不得从此初稿推断产品行为已通过。

## 21 条 route

| ID | Rust 与旧版等价 route | 验收动作与预期结果 | 平台边界 | 证据 / 失败恢复 |
|---|---|---|---|---|
| R01 | `/`（首页） | 直接打开首页；推荐歌单、榜单摘要和可用状态按当前平台返回。点一首可播放歌曲后，当前歌曲/队列/播放反馈一致；网络失败显示错误，空数据显示空态。 | D、W；在线接口的浏览器 CORS 按平台记录。 | 待生成：`docs/evidence/s6/routes/R01-home.md`。失败保留当前页面与数据，提供重试/搜索入口；播放恢复按 P01/P02。 |
| R02 | `/search` | 分别搜索非空歌曲、专辑、歌单关键词，切换五个平台及聚合搜索，追加可用分页；验证空关键词不发请求、屏蔽规则生效、较早响应不覆盖新词结果。结果行可进入详情/播放。 | D、W；逐项记录 Netease/QQ/Kuwo/Kugou/Migu 的实际 endpoint 与 CORS，不能用 Desktop 代替 Web。 | 待生成：`docs/evidence/s6/routes/R02-search.md`。网络/解析失败保留可重试状态；旧请求返回不能覆盖当前查询；按 O01。 |
| R03 | `/local` | D 选择一个/多个真实目录，扫描、重扫、移除目录；检查排序、损坏文件、元数据/内嵌或同名歌词/封面与权限错误。选择歌曲进入播放。 | D：Linux、Windows、macOS 分别验目录权限；macOS 单独验 `afconvert` fallback。W：明确显示不支持本地目录/文件扫描，保留已存状态展示。 | 待生成：`docs/evidence/s6/routes/R03-local.md`。取消选择不改目录；部分坏文件不丢弃其他曲目；权限/读取失败报具体错误，可重试。 |
| R04 | `/library` | 打开本地曲库，核对目录/曲目总数和排序；播放一首、加入队列，重启后与本地音乐状态一致。 | D、W；W 仅可展示已持久化数据，不可从浏览器访问桌面目录。 | 待生成：`docs/evidence/s6/routes/R04-library.md`。存储/扫描失败不伪报成功；从 `/local` 重试或恢复已有文档。 |
| R05 | `/favorites` | 收藏/取消收藏在线歌曲，重新打开并重启后验证在线收藏；确认不与网易云云喜欢或本地收藏混为一组。 | D、W；收藏本身本地持久化；在线曲目可播放能力仍受 provider/LX 条件约束。 | 待生成：`docs/evidence/s6/routes/R05-favorites.md`。写盘失败保留上次已提交值并报告可重试；服务不可用不应丢本地收藏状态。 |
| R06 | `/local-favorites` | 对本地歌曲收藏/取消收藏，重启核对列表；确认操作只改本地收藏，不改在线收藏。 | D、W；W 只可展示已导入/持久化的本地记录，文件访问仍不可用。 | 待生成：`docs/evidence/s6/routes/R06-local-favorites.md`。缺失文件仍保留记录并显示对应状态；持久化失败可重试。 |
| R07 | `/recent` | 播放不同来源曲目后核对最近播放顺序；验证 50 条上限、重启恢复和从最近播放重新入队。 | D、W；播放成功需真实宿主音频/有效浏览器用户手势。 | 待生成：`docs/evidence/s6/routes/R07-recent.md`。播放失败不记为成功播放；写盘失败不把内存状态冒充重启已保存。 |
| R08 | `/downloads` | D 下载在线和本地曲目，查看进度、成功文件与标签/可选外置歌词封面；取消时临时文件清理；完成/失败任务可移除，历史上限 100。 | D：三平台分别测文件权限和取消清理；W 明确不支持本地文件下载并展示已保存任务（若有）。 | 待生成：`docs/evidence/s6/routes/R08-downloads.md`。断网/写入失败报告任务失败，取消后不留下半文件；元数据 warning 不把已完成音频改判失败。 |
| R09 | `/playlist/:id` | 对已存在的自建和本地歌单 ID 分别直接打开，播放/入队其中歌曲并执行旧版支持的歌单操作；用未知 ID 验证空/不可用态。 | D、W；歌单资料本地持久化；本地歌曲文件播放另受 D/W 边界约束。 | 待生成：`docs/evidence/s6/routes/R09-playlist.md`。未知 ID 回到音乐库或明确提示；失败操作不删除已提交歌单，重试前显示当前状态。 |
| R10 | `/netease-playlist/:id` | 未登录时打开并进入登录门槛；登录后加载歌单并验证可用的编辑、加/删曲、公开/删除操作与确认反馈。 | D；W 仅在浏览器请求边界和 endpoint/CORS 实测通过后记录对应功能。 | 待生成：`docs/evidence/s6/routes/R10-netease-playlist.md`。登录失效/请求失败保留页面和本地状态并引导重新登录；不得伪造云端成功。 |
| R11 | `/online-playlist/:platform/:id` | 五平台分别以真实 ID 打开详情，检查标题/封面/曲目/分页或当前支持批次；导入我的在线歌单并可从详情播放。 | D、W；平台 endpoint、分页和 Web CORS 逐平台登记。 | 待生成：`docs/evidence/s6/routes/R11-online-playlist.md`。不支持 endpoint 明确报错/降级，不以另一平台内容冒充；重试不覆盖既有导入数据。 |
| R12 | `/online-album/:platform/:id` | 五平台分别打开专辑，核对元信息与曲目，检查曲目/艺人跳转和播放入口；验证空专辑和无效 ID。 | D、W；平台详情能力逐平台记录；MV 不属于跨平台承诺。 | 待生成：`docs/evidence/s6/routes/R12-online-album.md`。接口错误显示可重试状态；未知专辑 ID 保持明确不可用态。 |
| R13 | `/my-online-playlist/:id` | 直接打开已导入歌单，核对来源、曲目、自动更新和最近同步状态；触发或等待到期刷新，重启验证。 | D、W；刷新仅在该平台 provider/endpoint 可用时成功。 | 待生成：`docs/evidence/s6/routes/R13-my-online-playlist.md`。刷新失败保留原曲目/时间戳并记录 `lastSyncError`，之后可重试；不将 URL 保存为歌单数据。 |
| R14 | `/netease-home` | 未登录时显示登录入口；登录后检查账号/歌单数据和导航；注销/无效 Cookie 后回到未认证状态。 | D、W；Web 登录/私有 API 只在实际 CORS/代理边界通过时列为可用。 | 待生成：`docs/evidence/s6/routes/R14-netease-home.md`。认证/API 失败保持未登录或原有数据并显示错误；可重新登录。 |
| R15 | `/personal-fm` | 未登录显示登录门槛；登录后取 FM 曲目，执行播放、trash 和云喜欢操作，确认下一曲状态。 | D；W 逐项受 auth/endpoint/CORS 实测约束。 | 待生成：`docs/evidence/s6/routes/R15-personal-fm.md`。请求失败不改变云端成功状态；重新取曲/登录后可继续。 |
| R16 | `/toplist` | 切换各实际支持平台，载入榜单列表并打开榜单详情；空响应和接口错误与可用榜单区分。 | D、W；榜单 API/CORS 逐平台标记。 | 待生成：`docs/evidence/s6/routes/R16-toplist.md`。失败显示具体错误和重试路径，不显示缓存为实时成功。 |
| R17 | `/toplist-detail/:platform/:id` | 直接打开榜单，核对 ID、平台、曲目顺序和当前支持的分页行为；点曲目播放。 | D、W；验证每个支持平台；不可用的分页不臆造无限滚动能力。 | 待生成：`docs/evidence/s6/routes/R17-toplist-detail.md`。未知榜单/平台回到榜单页或明确报错；歌曲请求失败可重试。 |
| R18 | `/artist/:id` | 打开真实艺人详情，检查艺人信息、关联专辑/歌曲及可用播放跳转；网易云专属能力独立标记。 | D、W；只验 provider 实际支持的平台/字段，Web CORS 逐 endpoint 记录。 | 待生成：`docs/evidence/s6/routes/R18-artist.md`。缺少某一关联列表时保留已成功部分；整体请求失败可回退搜索并重试。 |
| R19 | `/album/:id` | 打开平台详情或旧版可导航的专辑 ID，核对专辑曲目、播放/队列和返回路径。 | D、W；依赖路由 ID 所含平台信息/旧行为；不推断跨平台统一 ID。 | 待生成：`docs/evidence/s6/routes/R19-album.md`。参数无法解析时明确提示并回到搜索/来源页，不加载错误专辑。 |
| R20 | `/playlist-explore` | 打开歌单广场，检查首次页和支持的分页追加；跨平台/筛选操作保留当前分类并正确处理空页。 | D、W；每个真实 provider 分别核验；W 受 CORS 约束。 | 待生成：`docs/evidence/s6/routes/R20-playlist-explore.md`。失败追加不得清掉已展示列表；重试当前页并避免重复项。 |
| R21 | `/daily-recommend` | 未登录显示登录门槛；有效登录时加载网易云每日推荐、播放曲目并重启核对账户状态。 | D；W 仅按真实 auth/CORS 结果标注。 | 待生成：`docs/evidence/s6/routes/R21-daily-recommend.md`。认证/API 失败维持登录引导或错误状态；重新认证/加载可恢复。 |

### 路由回退与导航总场景

| ID | 动作与预期 | 平台 | 证据 / 失败恢复 |
|---|---|---|---|
| N01 | 对 21 条 route 从地址栏直达、刷新、浏览器前进/后退和应用内链接导航；Rust Web history/deep-link 等价于旧 `HashRouter` 可分享链接，桌面窗口内页面地址稳定。未知 route、缺参数、非法百分号编码不崩溃、不误载其他资源，显示明确回退入口。 | D 与 W；Web 生产静态 server 必须配置刷新回退到 Rust 静态入口；记录旧 `#/...` 输入如何映射。 | 待生成：`docs/evidence/s6/navigation/deep-links.md`。若刷新 404 或旧链接不能恢复，不能删除旧入口；保留当前发布并修正 Router/server rewrite 后重测。 |

## Modal 与全局弹层流程（不计入 21 条 route）

当前源码核对：旧 `src/App.tsx` 全局挂载 Settings/CreatePlaylist/ImportPlaylist/Update/Login/LX update/GitHub announcement/local-tag-editor 弹窗。Rust `App` 只注册 21 条路由；`LoginModal` 在网易云页面被调用，`BackupModal` 仅由 `ui/pages/settings/mod.rs` 调用，但 Settings 页面目前未注册 route、sidebar 也无入口。`MvModal` 有组件定义但没有 Rust 调用者；Rust 搜索未发现创建/导入歌单、更新、LX 更新、公告或本地标签编辑的等价 UI caller。以下项是验收要求和具体缺口，不是当前已可访问功能。

| ID | 入口 / 流程 | 验收动作与预期结果 | 平台边界 | 证据 / 失败恢复 |
|---|---|---|---|---|
| M01 | 网易云 `LoginModal` | 验证 QR key→展示→每 1.5 秒状态轮询（扫码/过期/成功）和 Cookie 输入；成功必须通过账号验证并保存认证状态；关闭/无效 Cookie/网络失败不能显示已登录。当前 Rust UI 显示手动“检查状态”按钮，需验收自动轮询已接回旧行为；若确需保留操作差异，先由产品确认。 | D；W 逐项验证 browser HTTP/CORS，不可拿 Desktop 结果替代。 | 待生成：`docs/evidence/s6/modals/netease-login.md`。失败留在未登录并保留可重试入口；关闭应停止轮询/清理临时二维码状态。 |
| M02 | 网易云 MV modal | `MvModal` 目前只有组件定义，Rust 搜索未发现调用者。等页面/详情 caller 接入后，从网易云 MV 入口打开；有效视频可播放、关闭回原详情；无 URL/网络错误显示失败态。仅网易云链路，不承诺其他平台 MV。 | D、W（实际 endpoint/CORS 单独记）。 | 待生成：`docs/evidence/s6/modals/netease-mv.md`。未有 caller 时本项未通过；失败关闭/重试不污染歌曲播放器队列。 |
| M03 | `BackupModal` | 组件当前由未注册的 Settings 页面调用，尚无可达主 UI 入口。接线后逐项选择在线收藏、在线歌单、网易云 Cookie、LX 音源；导出 JSON，再按选择导入。断言 `auth.like_song_ids`/云喜欢 round-trip、schema/legacy parse、空选择和坏 JSON；不得恢复本地收藏、本地歌单、普通设置或 WebDAV 连接配置。 | 离线 JSON 在 D/W 按真实数据验证；WebDAV 需 S4 facade 和真实服务/权限。 | 待生成：`docs/evidence/s6/modals/backup-restore.md`。没有可达入口时未通过；坏 JSON/空选择不改状态；Cookie 无效保持未登录；任一 staged 恢复失败回滚旧状态并可重试。 |
| M04 | Settings 入口与页面 | Rust `Settings` 组件已存在但未注册在 21 条 `Route` 中，`Sidebar` 无打开动作，`AppState.show_settings` 也未见 caller。恢复旧版可达入口（modal 或明确的等价主界面导航，不额外把模态硬算新 route）；切换外观/字体/歌词/关闭行为、音频/缓存/屏蔽规则/源切换/同步/诊断等可保存项，重启验证。未接 host 控件明确不可用。 | D、W；窗口、托盘、目录、LAN 只能在 Desktop；普通状态两端分别验。 | 待生成：`docs/evidence/s6/modals/settings-entry.md`。当前不可达属于 route/modal UI blocker；保存失败需保留上次成功文档、显示错误且可重试。 |
| M05 | 创建歌单 modal | 当前 Rust 搜索未发现 CreatePlaylist modal 或等价 UI caller。接入后从真实歌曲入口创建普通/本地歌单，验证空名/重复 ID/取消规则；创建后出现在列表且可重开。 | D、W；只写本地歌单状态。 | 待生成：`docs/evidence/s6/modals/create-playlist.md`。缺 caller 时未通过；取消/校验失败不写入；存储失败可重试且不重复创建。 |
| M06 | 导入在线歌单 modal | 当前 Rust 搜索未发现 ImportPlaylist modal 或等价 caller。接入后从支持平台详情触发导入，核对 source/type/sourceId 去重、歌曲元数据和自动更新；重复导入仍只有一条记录。 | D、W；endpoint/CORS 逐平台验；不保存临时播放 URL。 | 待生成：`docs/evidence/s6/modals/import-playlist.md`。平台失败保留旧歌单、显示可重试错误；不得生成空成功记录。 |
| M07 | 本地歌曲标签编辑 | 当前 Rust 搜索未发现 LocalSongTagEditor modal 或等价 UI caller。接入后打开真实文件元数据、编辑旧版支持字段、保存后重新读文件并刷新列表；核验标签优先级、封面/歌词和损坏文件。 | D：Linux/Windows/macOS 文件权限分别记录；W 显示不支持，不触碰本机文件。 | 待生成：`docs/evidence/s6/modals/local-tag-editor.md`。缺 caller 时未通过；写失败保留原文件/列表并反馈错误，重新读取确认才记成功。 |
| M08 | 网易云歌单编辑 modal | `PlaylistEditor` 已由 NeteasePlaylistDetail 调用。更改名称/描述/标签、添加/移除歌曲并验证真实服务端结果及列表刷新。 | D；W 只有真实 auth/CORS 通过时单独验。 | 待生成：`docs/evidence/s6/modals/netease-playlist-editor.md`。认证/权限/API 失败保留服务端旧值并提示重新登录/重试。 |
| M09 | GitHub 更新 modal | 旧 App 全局挂载 UpdateModal；当前 Rust 只有 startup update check/service，未找到等价 modal caller。接线后对真实 release 检查，展示 changelog 与 OS/架构匹配资产；关闭/强制更新行为一致。 | D、W；下载/安装能力按 release target，W 不伪装安装桌面资产。 | 待生成：`docs/evidence/s6/modals/update.md`。无 caller 时未通过；网络失败不阻塞启动/替换当前版本；无匹配资产不报下载成功。 |
| M10 | LX 音源更新提醒 | 旧 App 全局挂载 LxSourceUpdateModal；当前 Rust 有 LX 类型/bridge 代码但未找到等价提醒 UI caller。接线后真实有效脚本有待处理更新时，打开/忽略/关闭仅消费对应提醒。 | D/WebView；必须验证实际 sandbox/RPC 和用户脚本。 | 待生成：`docs/evidence/s6/modals/lx-source-update.md`。未有调用者或实际脚本 fixture 时未通过；失败保留配置/提醒并允许重试。 |
| M11 | GitHub 公告 modal | 旧 App 全局挂载 GithubAnnouncementModal；当前 Rust 有 startup announcement service，但未找到等价 UI caller。接线后加载、关闭并重启验证 fingerprint；新 fingerprint 可再显示。 | D、W；依赖 GitHub 网络。 | 待生成：`docs/evidence/s6/modals/announcement.md`。无 caller 时未通过；网络失败不阻塞启动，fingerprint 写盘失败不能伪装已读。 |

## 六组跨页面核心流程

| ID / 组 | 动作与应观察结果 | 平台边界 | 证据 / 失败恢复 |
|---|---|---|---|
| P01 播放与换源 | 从首页、搜索、详情、收藏、本地库各至少一个入口播放；检查原平台→findMusic→LX scripts 顺序、配置顺序、真实解析 URL/实际音质、质量降级、URL cache、sticky source、用户拒绝/选候选。重复同首歌只复用有效 URL，不持久化临时播放 URL。 | D、W；需真实 `<audio>`/Dioxus WebView 事件桥和有效 LX/provider。W 每平台 CORS 分开验；本地音频见 L01。 | 待生成：`docs/evidence/s6/groups/P01-playback.md`。缓存/源失效清理后重新解析；无可用 LX/源显示错误，不伪造播放成功。 |
| P02 队列与恢复 | 验证 sequence/loop/single/shuffle、上一首历史栈、不喜欢规则、切歌 AbortError、音频 error/timeout/429 2–6 秒冷却、失败重试上限、跳到下一首和全队列耗尽提示；最近播放 50、播放历史 200。 | D、W；真实音频 host/webview；输出设备和宿主自动播放策略单独标记。 | 待生成：`docs/evidence/s6/groups/P02-queue-recovery.md`。AbortError 不显示错误；失败歌曲不记录成功；全失败停止并显示可操作错误。 |
| P03 播放器、效果与媒体会话 | 测试播放/暂停、seek/timeupdate/ended、音量/静音/模式/队列/音质；音效 EQ、混响、空间、ReplayGain/实时响度、速率；输出设备切换成功/拒绝/消失且暂停态不误恢复；两类睡眠定时。Media Session 支持项更新准确。 | D、W；WebAudio、`setSinkId` 和 Media Session 只按真实 WebView/浏览器支持验，不支持明确提示直通/不可用。 | 待生成：`docs/evidence/s6/groups/P03-audio-host.md`。播放事件异常显示状态且可恢复；设备失败保留原输出/播放状态；计时取消可回到持续播放。 |
| O01 在线搜索与目录 | 逐 Netease/QQ/Kuwo/Kugou/Migu 验歌曲/专辑/歌单搜索、推荐/榜单/歌单/专辑/艺人详情及分页；检查请求映射、排序、空响应、错误、缓存失效、聚合交错、stale request。未实现的 endpoint 作为明确失败/阻断，不按五平台对称性推断。 | D、W；每个平台×endpoint 独立记录真实网络和 CORS，fixture 与在线结果区分。 | 待生成：`docs/evidence/s6/groups/O01-online-providers.md`。429/网络/解析错误不写成功缓存，重试当前平台请求；Web 拒绝 CORS 保留平台级外部阻断。 |
| Y01 歌词与评论 | 在线/本地歌词经过获取→decoder→解析→LRC/KRC/QRC/YRC/TTML/AMLL/Mineradio 展示；translation/romanized/逐词对齐。测试无歌词、解码缺失/错误；歌曲评论分页与热门评论，网易云资源评论若属于已迁移范围单独记。歌词窗口显示/锁定/穿透/位置另见 T02。 | D、W；各歌词 provider/加密 decoder/平台评论 endpoint 有支持范围；macOS 菜单栏另测。 | 待生成：`docs/evidence/s6/groups/Y01-lyrics-comments.md`。歌词失败不阻塞播放，显示无歌词/错误状态；评论失败可重试不覆盖成功页。 |
| L01 本地音乐与文件 | 以真实多目录/含坏文件样例扫描；检查隐藏项过滤、排序、元数据、ReplayGain、封面、外置 LRC、标签优先级/写回、播放；下载本地曲目时验证真实文件复制及标签。 | D：Linux、Windows、macOS 各测文件/标签；仅 macOS 走 `afconvert` fallback。W 明确没有本地 directory picker、filesystem scan、tag write 或 file playback。 | 待生成：`docs/evidence/s6/groups/L01-local-files.md`。单文件坏/无权限不丢其他扫描结果；整体目录权限错误显示并可重选；W 不尝试访问本机路径。 |
| D01 旧数据读取与写回 | 用旧 `.sollin/store/*.json`/Zustand envelope、旧 Web localStorage key、真实导出的旧 localforage/IndexedDB 本地音乐文档启动；改状态→写回→退出重启核对字段、空值、排序和用户文档。migration 完成标记只在全部文档成功落盘后出现。 | D：旧 WebView origin/profile/export；W：真实 localStorage browser profile。 | 待生成：`docs/evidence/s6/groups/D01-storage-migration.md`。读取/落盘失败保留源数据、具体记录坏文档并允许下次重试；没有旧 origin/profile/export artifact 就标外部阻断。 |
| D02 备份与 WebDAV | 离线 JSON 四类可恢复项按选择 build/export/parse/restore，验证真实旧 JSON 和 `auth.like_song_ids`；包含 cookie 校验、LX restore、staging/commit/rollback、封面补全；WebDAV 真实服务验证 MKCOL/PUT/PROPFIND/GET/DELETE、权限失败和重启恢复。 | D、W：离线 JSON；WebDAV 逐目标服务认证/CORS/权限验。恢复范围不含本地收藏/歌单、普通设置、WebDAV 连接配置。 | 待生成：`docs/evidence/s6/groups/D02-backup-webdav.md`。权限/远端失败不覆盖本地；任一 staged restore 失败恢复原数据并保留可重试输入。 |
| D03 LAN 同步 | Desktop host/client 连接码、配对与信任、revision/同源丢弃/无变化不回环、400ms 延迟推送/重连；确认在线收藏合并和其它限定字段覆盖；特意检查不传本地音频、Cookie、播放 URL、WebDAV config。 | 只在 Desktop native host 验；W 显示不可用，不开端口或静默启用。 | 待生成：`docs/evidence/s6/groups/D03-lan-sync.md`。断线/冲突/无效连接码保留本地状态，显示 error；重连不推送空初始状态覆盖远端数据。 |
| T01 Desktop 窗口与系统集成 | 测单实例、保存/恢复窗口边界、mini mode、置顶/透明度、close ask/background/quit、托盘菜单、全局快捷键、系统媒体控件/播放器状态同步；覆盖应用重启。 | Linux/Windows/macOS 分别跑对应平台。不能以 Linux 编译或模拟器代替 Windows 缩略图按钮/macOS Dock/菜单栏。 | 待生成：`docs/evidence/s6/groups/T01-desktop-shell.md`。平台 API 不支持时状态明确、设置不报告成功；崩溃/关窗后从最近成功窗口状态启动。 |
| T02 Desktop lyrics / native boundaries | 打开歌词窗、显示/隐藏、锁定/鼠标穿透、置顶/位置/阴影；macOS 菜单栏同步；验证真实 host bridge 与主窗口播放状态。检查目录选择/下载目录/打开文件夹等 host 操作。 | 真实 Linux/Windows/macOS 桌面；W 明确列出不支持边界。 | 待生成：`docs/evidence/s6/groups/T02-desktop-adapters.md`。创建/同步窗口失败保持主播放可用并报告错误；Web 不显示桌面操作成功。 |

## 证据状态汇总

| 范围 | 当前已知状态 | S6 完成条件 |
|---|---|---|
| 21 routes + direct links | 路由结构已映射；route-level 产品验收记录尚未在本矩阵执行。 | R01–R21 与 N01 在 D/W 可支持路径均有可复核结果；平台外部阻断按平台/endpoint/owner/resume condition 单列，不能影响无关项。 |
| Modals | Rust 中已有部分 modal/page components，但未由此证明各入口可用。 | M01–M11 按旧可见流程有入口、状态、取消/失败与恢复结果；未接 host 能力明确标注。 |
| Core groups | 模块测试与产品 E2E 证据分开。 | P/O/Y/L/D/T 全部有真实目标证据，旧持久化/备份/sync 以有效样例闭环。 |
| Build/platform/coverage | 由 S6-02/S6-03 与最终门禁独立收集。 | 本表所有路径连到 release candidate；覆盖四维与所有平台状态可追溯，缺失项不写成通过。 |

