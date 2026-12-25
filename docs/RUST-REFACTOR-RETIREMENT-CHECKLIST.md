# Rust 重构旧栈退役门禁与回滚清单

> This is an archived Sollin-to-Rust migration checklist. Lilt now owns the Rust source, build scripts, and release workflow; references below to Electron cutover describe the former in-repository migration plan.

**适用任务：** S6-04。此文只授权形成退役条件和回滚操作；没有任何条目本身授权删除 React/Electron、npm 依赖、旧数据或发布包。
**目标：** 在 Rust 成为可验证生产入口之后，按依赖顺序移除不再需要的 TypeScript/Electron 应用实现；旧数据、备份、同步 wire 和用户 LX 脚本保持可读可用。
**验收矩阵：** [`RUST-REFACTOR-ACCEPTANCE-MATRIX.md`](./RUST-REFACTOR-ACCEPTANCE-MATRIX.md)。
**行为基线：** [`功能流程文档.md`](./功能流程文档.md)；阶段门槛见 [`RUST-REFACTOR-REQUIREMENTS.md`](./RUST-REFACTOR-REQUIREMENTS.md) §1、§7–§9。

## 现在的候选入口与退役对象

以下是当前仓库中可查到的旧栈锚点，不是删除清单的执行记录：

| 类别 | 旧入口/候选文件 | 退役前必须确认 | 保留/迁移边界 |
|---|---|---|---|
| 桌面启动 | `package.json` 的 `main: dist-electron/main.js`；`electron/main.ts` | Rust 发布桌面包由实际 Rust binary 启动，Electron 不再是生产 BrowserWindow/IPC 宿主；Rust package 安装和冷启动通过。 | 在 Rust 发布替代验证和回滚窗口结束前保留上一版 Electron 安装包/源码 revision；源代码可后续清理，不可清用户安装资产或资料。 |
| Web/React 入口 | `index.html`、`src/main.tsx`、`src/App.tsx`、`src/pages/**`、`src/components/**`、`src/stores/**`、`src/services/**`、`src/utils/**`、`src/vendor/**`、`src/types/**`、`src/index.css` | Rust WASM/static bundle 可从部署 URL 打开、刷新、直达 21 条 route；旧 HashRouter deep-link 的迁移规则有可恢复验证。 | 任何仍用于只读迁移/对照的黄金数据、fixture 和行为基线不得因实现代码清理而删除。 |
| Electron host 与 preload | `electron/main.ts`、`electron/preload.ts`、`electron/appDataStore.ts`、`electron/dataSync*.ts`、`electron/lxSource*.ts`、`electron/httpRequest.ts`、`desktop-lyrics.html` | 对应 Rust native service/host caller、窗口能力、文件能力、数据协议/错误恢复均有真实目标证据；不只要求同名模块存在。 | 用户导入的 LX JS 源脚本不是旧应用实现，必须继续可导入、可执行；LX shim 若仍是插件协议必要最薄边界，不随应用代码一并误删。 |
| Electron 编译/打包配置 | `electron/tsconfig.json`、`tsconfig.node.json`、`tsconfig.json`、`vite.config.ts`、`build/**`、package scripts 与 `electron-builder` 配置 | Rust 发布脚本及 CI 能独立产出 `release/` 和 `dist-web/`；安装器、资源、平台 metadata 和更新资产路径实际有效。 | 继续使用的应用图标/许可/发布说明等资源应由 Rust packaging 继续引用；不因来源于旧 builder 就删掉。 |
| npm 依赖 | `package.json` / `package-lock.json` 中 React/Vite/Electron、preload/IPC、播放器、歌词、文件 metadata 等旧实现依赖 | 用真实静态引用审计逐项分类：只供旧生产代码的才可移除；构建/工具/迁移 fixture/许可必要项另有 owner 与保留原因。 | 不删除纯 fixture/reference、本地用户脚本格式或 Rust 发布工具仍使用的依赖；不能凭包名批量裁剪。 |
| 旧运行数据 | `~/.sollin/store/*.json`、Web `localStorage`、旧 Electron WebView origin 中 localforage/IndexedDB 本地音乐文档、备份 JSON、WebDAV/LAN wire 数据 | Rust cold start、typed 写回、重启和旧格式回读均有成功证据；坏文档/读写失败有可重试恢复证据；旧 profile/localforage 迁移在清除旧 WebView 前完成。 | 不在退役里迁移、重命名、清理或覆盖用户数据；备份 schema、字段名、空值语义、同步协议不改。 |

### 当前观察到的发布阻断（清单编写时）

- `package.json` 仍以 `dist-electron/main.js` 为主入口，旧 Electron + React 生产链仍存在。
- `scripts/build-rust-release.sh --offline` 已存在，约定把预先构建的 `target/release/lilt` 和 `target/wasm32-unknown-unknown/release/lilt.wasm` 打包到 `release/`、`dist-web/`。脚本复制 [`scripts/serve-rust-web.py`](../scripts/serve-rust-web.py)，`run-web.sh` 通过它提供无扩展名路径回退至 `index.html`；`package.json` 已定义 `electron:rollback` 为 `cross-env SOLLIN_ENTRY=electron npm run electron:dev`，而 `electron/main.ts` 明确接受该 entry。**这些路径已实现，但尚未在最终 candidate 上实跑并验证刷新深链、打包资产和回滚可操作性**；它们不是“实现缺失” blocker，相关最终证据仍属于 G4/N01/G9。
- `scripts/rust-coverage-gate.sh` 文件已经存在，但其存在不等于覆盖门禁通过；最终要用原始报告证明 lines、branches、functions、statements 四项均为 100%，statements 不能以 LLVM regions 冒充。
- S6-01 的 route/modal/跨页面平台端到端证据尚待最终批次逐项填入验收矩阵；矩阵初稿的路径是待生成证据位置。
- 旧 Electron WebView 的实际 origin/profile 或一次性 localforage/IndexedDB export artifact 尚未提供，legacy extraction 也尚无真实 WebView reader/启动 caller；D01/G6 旧本地曲库迁移不能靠现有 schema fixture 宣称通过。
- Windows/macOS runner 与真实平台验收证据尚不可用；Linux 构建不能替代 G7。
- 当前 coverage contract/runner 仍记录 coverage instrumentation 和 source-level statements collector 缺失；不能在当前状态证明 G3 的四维 100%。
- `wasm-bindgen` 不在当前 shell 的 PATH；Web release package 需要固定版本并在最终构建机缓存。不能用在线隐式安装跳过离线 build 合同。

这些差距由 `build-release` / `quality-coverage` / `release-integrator` 分别推进；只阻断它们所涉及的打包、覆盖、产品验收与退役，不妨碍完成独立的 Rust 源码工作。没有 Cargo 命令在此文档任务中运行。

## 删除前的强制 Gate

**任何一个 gate 未通过、无原始证据或仍有 blocker，旧入口和实现不得删除。** 先锁定完整候选 revision / release manifest，再按下表确认。构建或门禁失败后把错误归还对应 owner，修复同一候选；不能通过删旧测试、改阈值、重写文档含义或禁用失败平台来把 Gate 改绿。

| Gate | 通过条件 | 必留证据 | 状态 |
|---|---|---|---|
| G1：S1–S5 冻结与契约完整 | 全阶段任务有实现/测试/调用者，公共 contract 稳定；所有 in-scope blocker 有 owner/resume condition；生产路径、格式、错误与平台边界按原合同，不把模块实现当产品调用链。 | 阶段 ledger/合并候选 revision；接口审查；修改范围和剩余事项。 | 待最终门禁 |
| G2：全量自动测试与质量检查 | 在最终统一批次实际运行 `cargo fmt --check`、`cargo test --offline --no-fail-fast`、Desktop all-target Clippy (`-D warnings`)，对应任何失败修复后对适用范围重验；不以历史 baseline 结果代替当前 candidate。 | 完整命令行、退出码、日志、target/features/toolchain；错误修复对应的再次结果。 | 待最终门禁 |
| G3：四维覆盖门禁 | 唯一命令 `bash scripts/rust-coverage-gate.sh` 在当前 candidate 可运行；阈值从 `.coverage-thresholds.json` 读取且保持 lines/branches/functions/statements 各 100%；故意未覆盖 fixture 分别证明每维低于阈值会失败；实际产品代码 coverage 四维全过。不得将 LLVM regions 当 statements，不得删低覆盖源码/分支来伪造 100%。 | runner 原始 JSON/report、tool/version、逐维 covered/total/percent、阈值文件、四类 fail fixture exit status、CI 阻断结果。 | **当前阻断：实际 collector / statements 语义待 S1-A01/S6-03 解决。** |
| G4：Desktop 与 Web 构建/资产 | Linux Desktop release、WASM Web release/static bundle、`scripts/build-rust-release.sh --offline` 资产打包均通过；产物路径、可执行入口、静态 server 路由刷新 fallback、必要资源和离线固定工具版本明示。 | 命令/产物清单、toolchain/version、Linux binary launch 日志、静态 server deep-link smoke 记录、打包内容清单和恢复命令。 | **当前未验收：最终构建/打包尚未运行。** Web route fallback 和 Electron rollback command 已有实现，待最终 candidate 验证；`wasm-bindgen` 当前不在 PATH，最终构建机须缓存脚本锁定版本。 |
| G5：S6-01 产品验收矩阵 | R01–R21、N01、modal M01–M11 和 P/O/L/D/T groups 按矩阵执行；所有正常场景和重要错误/恢复场景有证据。Web、Linux、Windows、macOS 分别填实际支持项；把外部服务失败定位到平台/endpoint/owner/resume condition，不用另一个 OS/host/平台替代。 | `docs/evidence/s6/**` 原始验收结果、截屏/日志/真实 fixture 标识；矩阵每行状态与链接。 | 待最终门禁 |
| G6：数据与部署升级恢复 | 真实旧 store、Web localStorage、旧 Electron WebView/localforage/IndexedDB 文档迁入/重启回环；真实旧 backup JSON、WebDAV/LAN wire fixtures round-trip；Rust-first release 可安装、更新、回滚，原数据不丢。 | 旧输入样例来源/授权、迁移结果和恢复前后状态、备份/回滚记录。 | 待最终门禁；旧 WebView profile/artifact 未提供时具体标外部阻断。 |
| G7：平台专属行为 | Linux Desktop、Windows 和 macOS 的构建以及各自托盘、快捷键、窗口、媒体控件、歌词窗口、目录/标签、转码、打包行为在真实对应 OS 验证；Web 的明确限制和真实 endpoint CORS 另验。 | 每个平台的 runner/OS 版本、实际 binary/package、手测动作、结果和错误恢复。 | Windows/macOS 当前没有本机证据；等对应平台 runner。 |
| G8：旧入口引用审计 | 下述 `rg` 审计没有尚未迁移的 Rust 生产路径、构建脚本、README 指令、发布清单或代码生成/测试需要的旧实现引用；每个命中分类并有 owner。旧依赖仍有引用的逐项证明可删/保留。 | 命令输出或按分类保存的审计记录、依赖差异。 | 待最终门禁 |
| G9：独立可恢复旧版 | 有已验证上一版 Electron 安装包/校验来源、配置/用户数据恢复方式和可操作回滚命令；对 Rust 运行后写入的每个 document，证明旧版能安全读取，或在激活前保留可恢复副本与明确恢复步骤。 | 旧版实际安装包位置、版本、恢复流程及试演结果；不允许仅写“git revert”。 | 待最终门禁 |

## 引用审计：确认旧入口没有活的消费者

Rust release candidate 准备好后、删除任何文件前，执行并阅读完整命中；`rg` 的非零退出若表示无匹配可接受，读取错误则需修复。只读候选仓库，不以全树替换或删文件掩盖引用。

```bash
# 桌面 / Web 入口与旧 build 生产引用
rg -n 'dist-electron/main\.js|electron-builder|electron:compile|electron:dev|electron:build|vite build|src/main\.tsx|src/App\.tsx' \
  package.json package-lock.json README.md README.en.md index.html electron tsconfig*.json vite.config.ts scripts .github 2>/dev/null

# React、Electron IPC 与 renderer preload 公开 API 的消费点
rg -n "from ['\"](react|react-dom|react-router-dom|zustand|electron)['\"]|window\.electronAPI|electronAPI\.|ipcRenderer|ipcMain" \
  src electron index.html desktop-lyrics.html scripts package.json package-lock.json 2>/dev/null

# 旧 TypeScript/Electron 模块之间的引用（逐项处理，不只搜入口）
rg -n "from ['\"](@/|\.\.?/)|require\(['\"]" src electron --glob '*.{ts,tsx,js,mjs,cjs}'

# 被旧栈专属配置、native assets 或动态加载引用的资源
rg -n 'build/Release|qrc_decode|desktop-lyrics|dist/|dist-electron|node-taglib-sharp|music-metadata|localforage' \
  package.json package-lock.json electron src scripts README.md README.en.md

# Rust 是否仍以旧 package/npm/Electron 入口为生产依赖
rg -n 'npm|electron|dist-electron|src/main\.tsx|react|zustand' rust scripts .github README.md README.en.md 2>/dev/null
```

审计通过不是“关键字全仓库为零”：文档中描述迁移、fixture 中的旧 wire、保留的 user LX script API 可以合法保留。每个命中按以下类别处置：

1. **运行时依赖：** 尚有旧业务逻辑、旧 bridge/preload/API consumer、旧 route 或旧 UI caller——阻止删除对应实现。
2. **工具/资产依赖：** Rust 构建、平台图标、许可证、用户迁移 fixture 仍使用——转给新 owner 并更新 consumer 后再移旧引用。
3. **文档/历史/fixture：** 作为旧行为或数据合同证据——更新成“legacy fixture/reference”并保留，不得误删。
4. **真实外部依赖：** 平台 runner、旧 WebView export/profile、授权数据等——只阻断相关 Gate，写 owner 和可恢复条件。

## Gate 通过后的建议退役顺序

每步都是有条件的工作，不提前落盘删除；一小组删除完成就对引用和目标构建复核。顺序先移入口、再移消费者，避免源码仍启动旧 host：

1. **确定 Rust 生产入口与回滚点。** 固定候选 release manifest，确认 `release/`、`dist-web/`、平台安装包与旧版回滚包可运行；先让 Rust 发版/CI 成为主路径。保留一个已核验 Electron rollback artifact，直至稳定窗口结束。
2. **停用旧 npm production scripts/entry。** 只有 Rust 包已成为实际分发入口，才修改 `package.json` 的 `main`/scripts/package files/CI；旧 README 的 dev/build/install 命令同步更换。任何 E2E、脚本、开发回滚仍依赖 Electron 时，不移其所需项。
3. **移除已无 caller 的 Electron host。** 先去掉 Rust 发布路径不再消费的 preload/IPC adapter、BrowserWindow/Tray/globalShortcut/download/local-music/LX/sync/lyrics/window implementation；每组前置 Rust caller 与平台验收都必须通过。不要将 `electron/dataSync*` 等协议文件与数据 schema 混删。
4. **移除 React application modules。** `src/**` 只在 Rust route、页面、组件、服务、state、decoder、数据迁移和异常路径替代证据通过后逐域删除。页面不等价或 route 无证据的部分一律保留旧入口，不可把失效占位替代为“完成”。
5. **移除 npm package/lock 与 build-only config。** 按 G8 命中分组，仅删除已确认无 consumer 的 React/Electron-only dependencies、Vite/TypeScript/Electron compiler 配置和旧打包资源引用；刷新 lockfile 后，用 Rust-only clean install/build/CI 入口验证。不得顺手清理仍需要的工具或资源。
6. **更新剩余说明与发布清单。** README 功能清单、平台说明、入口、安装、数据、故障处理与恢复流程指向 Rust；旧实现说明只保留在功能基线/契约 fixture 文档中，标明它是迁移参照。

实施过程中若任何删除引入 route/API/文件数据/发布回归，停止后续退役，按本页回滚恢复被删代码并保留失败产物/日志；修复并重跑相关 Gate 后再继续。

## 回滚预案

### 触发条件

- Rust 生产包无法启动、关键用户链路失败，或 S6 matrix 出现保护正常用户操作的 critical/major failure。
- Linux/Web/Windows/macOS 的已支持发布目标缺失、安装或更新异常；Rust coverage gate 未测出失败/指标有不可信来源。
- 真实旧数据迁移、写回、备份恢复或 LAN/外部协议改变字段/语义，或恢复失败可能丢数据。
- 旧入口删除后发现未迁移的 production consumer，且当前发布行为不可接受。

### 具体操作

1. **暂停推广新产物**，保留 Rust release package、失败日志、coverage 原始报告和用户诊断信息；不要清理 target、profile、备份或安装包作为排障捷径。
2. **恢复上一版入口/实现**：使用 G9 已验证的上一版安装包与源码/release manifest，或从明确的变更 revision 恢复仅本次删除的入口、Electron/React 实现、package entry/scripts、assets。不要执行破坏性的整树 reset，也不要覆盖其他人的更改。
3. **恢复数据可读性**：优先让上一版在原数据上读回；只有确认旧版不能读取 Rust 新写数据时，按 G9 试演过的步骤先保留当前文档副本，再恢复此前文档。绝不清空 `~/.lilt`、Web localStorage、旧 Electron profile 或备份文件来“重置”。
4. **验证旧包**：实际启动上一版并确认用户库/认证/本地音乐/下载/播放偏好等被保留，检查桌面系统能力；Web 验旧 hash deep-link 和刷新。回滚验证未通过前保持发布停止。
5. **记录并返修**：标明受影响的 matrix rows、failure evidence、用户数据影响、owner 和 resume condition。修复后从受影响的测试/构建/平台/覆盖 Gate 重新开始；涉及公共 contract、App 注册、coverage runner 或 packaging 的变更按 requirements §7.3 重跑完整候选门禁。

### 回滚能力验证要求

- 新旧桌面包在使用同一 `~/.lilt` 时不得互相覆盖未识别字段；旧版本打开 Rust 写入的 store 文档是实测条件，不是猜测。无法保证时，激活新 release 前必须留有可读、可还原的完整数据副本和一条可演练的恢复路径。
- Web localStorage/localforage 的旧 origin/profile 不可被新包覆盖或删掉；Rust Web 升级/回滚均以相同 origin 下的数据实测。
- 备份 JSON、WebDAV 目录和 LAN 消息格式不得因退役调整；已有旧版与 Rust 版互通证明是 G6 的一部分。
- 安装包回滚是服务恢复手段；`git revert` 只恢复源码，不恢复用户数据、已删除安装资产或旧 WebView profile。

## 最终退役签核

只有 G1–G9 全部有实际通过证据且 S6-01 矩阵没有未处理 blocker 后，才由 `release-integrator` 将状态改为“可退役”。每个文件/依赖组删除后更新此表，并重跑引用审计；任何真实外部阻断都需保持在对应行，写明 owner 和恢复条件。**没有通过记录时最终状态保持“禁止删除旧栈”。**

| 退役步骤 | Owner | 证据路径 | 结果 |
|---|---|---|---|
| G1–G9 最终候选门禁汇总 | `release-integrator` | `docs/evidence/s6/retirement/gates.md` | 待执行 |
| Rust production entry 与发布/回滚包 | `build-release` / release owner | `docs/evidence/s6/retirement/releases.md` | 待执行 |
| Electron host / preload / IPC retirement | `release-integrator` + 相关 host owner | `docs/evidence/s6/retirement/electron.md` | 待执行 |
| React routes / pages / services retirement | `release-integrator` + UI/service owners | `docs/evidence/s6/retirement/react.md` | 待执行 |
| npm dependency/config retirement | `build-release` | `docs/evidence/s6/retirement/npm.md` | 待执行 |
| 旧数据恢复和回滚试演 | `release-integrator` + storage owner | `docs/evidence/s6/retirement/rollback.md` | 待执行 |

