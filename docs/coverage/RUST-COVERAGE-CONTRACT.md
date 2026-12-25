# Rust 覆盖门禁契约（S1-A01）

**状态：** S1-A01 合同已由 S6-03 落为 `scripts/rust-coverage-gate.sh`、五个 fixture descriptor 和 `.coverage-thresholds.json` 中的 enforcement command。runner 的 `--self-test` 只检查阈值解析与 fixture schema，不运行 Cargo 或覆盖 instrumentation；真实四维门禁仍受本机覆盖工具与 source-level statement collector 缺失阻断。CI 接线仍由 `build-release` 负责。

## 1. 结论与阻断

仓库当前的唯一门槛仍是 `.coverage-thresholds.json` 中的四项 100%：`lines`、`branches`、`functions`、`statements`。Rust 标准覆盖链路可以可靠提供前三项的 **line/branch/function** 记录，但它提供的是 LLVM **regions**，不是 source-level **statements**。

当前不能把以下任何值命名或换算为 `statements`：

- `llvm-cov` / `cargo-llvm-cov` 的 `regions`；
- 把每行当作一条 statement 的 `lines`；
- MIR 的内部 `Statement` 数量；MIR 还包括 `StorageLive`、编译器生成的赋值等非源代码语句；
- 依赖函数或分支计数推导出的估算值。

**Exact external blocker（交给 S6-03）：** 基线记录的环境没有 `cargo-llvm-cov`、`llvm-cov`、`grcov` 或 `cargo-tarpaulin`；即使安装 `cargo-llvm-cov`，它也没有 Rust source-level statements 输出。要让四项门槛成为可信的阻断命令，必须先提供一个能为每条 Rust 源语句建立稳定 ID、执行计数和 source span 的 collector（或提供经过验证的等价工具）。在该 collector 可用前，`statements` 的状态必须是 `unavailable`，runner 必须失败并报告 blocker；禁止将 `regions` 改名为 `statements`、静默跳过该维度或调低阈值。**Owner：** `quality-coverage`（S6-03）；**resume condition：** collector 与 `statements-missing` fixture 通过独立证据验证。若仍找不到可信 collector，coordinator 必须把“保留四维门槛还是显式改变门槛契约”的决定交给用户，不能在 runner 内自行选择。

覆盖 runner 执行时会写出实际 host triple、rustc cfg、已检测工具版本和四维 threshold。`--self-test` 通过 shell/JSON 静态检查 fixture descriptor 与阈值解析，但不能证明 fixture 覆盖率结果。本阶段没有执行 Cargo、coverage instrument 或覆盖命令。工具可用性结论沿用 [`RUST-REFACTOR-STATUS.md`](../RUST-REFACTOR-STATUS.md) 的基线记录。

### 1.1 工具调查记录

| 工具/链路 | 能提供的语义 | 不能满足的契约 | 本机基线 |
| --- | --- | --- | --- |
| `rustc -C instrument-coverage` + `llvm-cov` | Rust/LLVM source-based line、function、region；`llvm-cov` 可从 branch view/export 给出 branch edges | 不产生 source-level statement ID/count；`rustc` 只生成 profile/mapping 数据 | `llvm-cov` 不可用；本阶段未执行 instrument |
| `cargo-llvm-cov` | 对 Cargo 测试的 LLVM instrumentation 封装，可汇总 line/function/region/branch 报告 | 没有 Rust statements 维度；`regions` 仍是 region，不得重命名 | 不可用 |
| `grcov` | 处理 Rust/LLVM 或 gcov profile，并输出其支持的 line/branch/function 格式（具体字段随 backend/version） | 没有可验证的一一对应 source-level statements 语义 | 不可用 |
| `cargo-tarpaulin` | ptrace/LLVM 后端的 Rust line coverage；部分版本/后端可报告 branch | 没有稳定的 source-level statements；后端差异不能改变本契约 | 不可用 |

因此“换一个常见工具”不会自动解除 blocker：S6-03 仍需验证该工具的 raw records、分母和 target/cfg 语义，并在无法提供 statements 时 fail closed。

## 2. 四个指标的固定语义

S6-03 只能从一个明确版本的工具报告中读取指标，不能混合不同工具的分母。报告应同时保留 `covered`、`total`、`percent` 和 `threshold`。缺少字段或工具没有生成该 metric 时是 `unavailable`；`lines`、`functions`、`statements` 的 `total == 0` 是错误。`branches` 可以在工具明确报告“该 target 没有可插桩分支”时以 `0/0 = 100%` 表示 vacuous pass，不能把缺失的 branch 字段误当成这个情况。

| 指标 | 允许的来源与分母 | `covered` 的含义 | 不能做的事 |
| --- | --- | --- | --- |
| `lines` | LLVM source-based coverage 的 line records；只统计该 target 实际编译、且路径在 `src/**` 的记录 | 该行至少有一个执行计数大于 0 的可执行 coverage region | 把空行、注释行或未编译的 `cfg` 行算进分母；用 regions 数量代替行数 |
| `branches` | LLVM branch records（`llvm-cov` 的 branch view/export）；分母是每个被插桩条件的可观测分支边 | 分支边执行计数大于 0 | 用 regions、`if` 关键字数量或 match arm 文本数量推导；没有 branch records 时假装为 100% |
| `functions` | LLVM function records；按工具报告的 function identity 计数，保留 generic/instantiation 的原始记录语义 | function record 的入口计数大于 0 | 自行按函数名去重；把测试 harness 或生成函数无记录地混进生产分母 |
| `statements` | **必须是独立的 source-level statement collector**。每条记录要有稳定 ID、源文件/span、执行计数和 target/cfg 身份 | statement ID 的执行计数大于 0 | 使用 `regions`、lines、MIR 内部 Statement 或任何启发式映射冒充 statements |

### 2.1 为什么 regions 不能是 statements

LLVM coverage mapping 以 source range 为 region；一条 Rust 语句可能产生多个重叠 region（例如短路布尔表达式、`match`、宏展开和 async/await），多个语句也可能共享一个 region。region 的分母和语句的分母不是一一对应关系，无法通过加总、去重或按行折算得到可信 statements。S6-03 的解析器即使保留 `regions` 供诊断，也必须在最终 JSON 中将其标记为 `diagnostic_only`。

### 2.2 语句 collector 的最低契约

在没有现成工具时，S6-03 可以实现独立 collector，但必须满足以下条件后才允许把状态写成 `available`：

1. 语句集合来自 Rust 源级语法/稳定编译表示，明确排除注释、空白、item 声明和不可执行的编译器生成节点；规则要记录在 collector 版本中。
2. 每条语句在展开和 `cfg` 过滤后有唯一 `(file, span, id)`；宏、泛型、async/await、`#[cfg]` 和 `#[cfg(test)]` 的处理方式必须固定并有 fixture 证据。
3. 执行计数来自真实插桩运行，而不是从行或 region 反推；同一源语句多次执行只增加计数，不重复增加分母。
4. collector 对 fixture 的已覆盖和故意未覆盖样例产生预期结果，并在不同优化级别下不改变 statement 集合。
5. collector 的版本、源码范围、target 和 features 写入 runner JSON；任何解析失败都返回 `unavailable` 并阻断门禁。

如果这些条件尚未满足，S6-03 只能实现前三项和 fail-closed 的 `statements` blocker，不能宣称四维门禁通过。

## 3. 覆盖范围、target 与 cfg policy

### 3.1 生产 crate 的默认覆盖 invocation

默认 runner 入口固定为仓库根目录下的 `Cargo.toml`，使用 native Desktop 测试目标：

- target：当前执行主机的 native triple（最终报告必须写出完整 triple，不能只写 `native`）；
- features：`--no-default-features --features desktop`，禁止把 `desktop` 与 `web` 合并成一个覆盖分母；
- source scope：`src/**/*.rs` 中实际编译到该 target 的 coverage records；
- excluded paths：`tests/**`、`docs/coverage/fixtures/**`、`target/**`、外部依赖、构建产物和工具生成文件；
- test harness 本身不进入 source scope。`src` 内的 inline `#[cfg(test)]` 只有在工具确实给出该 source span 的 coverage record 时才会出现在报告中；runner 不得猜测或把不存在的记录补成已覆盖。

该 invocation 的结果是 **native Desktop target 的 coverage**，不能写成“所有 Rust/WASM/平台代码的 coverage”。报告中必须保存 `target`、`features`、`cfg` 摘要和 source filters。

### 3.2 Web/WASM 与平台专属 cfg

- `--no-default-features --features web` 的 WASM 构建/检查属于独立 build gate，不得把 native LLVM 报告标成 WASM coverage。
- 只有在存在能真实运行并输出四项指标的 WASM collector 时，才可新增一个 Web coverage matrix entry；没有 collector 时明确列入 `unmeasured_cfg`，不能静默合并到 native 分母。
- `target_os = "windows"`、`"macos"` 等分支同理：Linux native 报告不覆盖它们；相应平台的 coverage/行为验证必须在该平台 runner 上单独记录。
- 任何 `cfg` 造成的排除都要写入报告：`excluded_cfg: [{expr, files, reason}]`。不允许通过改源文件、强行打开互斥 feature 或伪造 cfg 让未测代码进入已覆盖分母。

### 3.3 target 目录与可重建产物

runner 必须尊重调用者提供的 `CARGO_TARGET_DIR`；没有提供时使用仓库内的可重建目录（最终批次约定为 `$PWD/target`）。fixture 和报告临时文件放到独立临时目录，退出时只清理自己创建的临时文件，不删除源码、Cargo.lock、fixture 或其他 agent 的产物。阶段 S1–S6 不创建 target；本契约只供最终门禁实现使用。

## 4. 故意未覆盖 fixture 规范

fixture 的目的是证明“任一维低于 100% 都会阻断”，而不是给生产 crate 增加无法覆盖的代码。fixture 放在 `docs/coverage/fixtures/`（或 runner 创建的临时副本）并且永远不属于生产 source scope。每个 case 必须是无网络、无平台依赖、确定性 Rust 源码；不得用成功 mock 替代真实插桩执行。

### 4.1 descriptor schema

每个 case 提供一个 `fixture.json`：

```json
{
  "schema": "sollin.rust-coverage-fixture.v1",
  "id": "branches-missing-arm",
  "target": "native",
  "features": [],
  "source": "src/lib.rs",
  "tests": "tests.rs",
  "expected": {
    "mode": "fail",
    "metric": "branches",
    "minimum": 0,
    "maximum": 99.999999
  }
}
```

`target` 在执行时必须解析为实际 triple；`minimum`/`maximum` 只用于 fixture 断言，不得覆盖 `.coverage-thresholds.json`。runner 在 fixture mode 中读取同一份阈值文件，并把非零 gate 结果视为该 case 的预期成功；如果指定 metric 没有记录或被标记 `unavailable`，fixture 断言失败而不是通过。

### 4.2 必须具备的 cases

| case | 构造 | 预期 | 稳定性要求 |
| --- | --- | --- | --- |
| `all-covered` | 一个小模块，所有函数都调用，条件的两条边都执行 | 四项均达到 100%（语句 collector 不可用时整个 case 为 blocker） | 不含宏、async、平台 `cfg` 或外部依赖 |
| `lines-missing` | 至少一个可执行源行永远不执行 | `lines < 100`，gate 非零 | 未执行行与已执行行分开，避免换行格式改变语义 |
| `branches-missing-arm` | 同一可执行行上的条件/`match` 两条边只执行一条 | `branches < 100` | 让 line metric 尽量保持 100%，验证 branch 不是按行推导 |
| `functions-missing` | `#[inline(never)]` 的公开函数编译进 crate 但测试不调用 | `functions < 100` | 禁止依赖 dead-code warning；函数必须保留在可观测编译单元 |
| `statements-missing` | 至少一条 source-level statement 与同一行的其他语句区分开，但测试不执行该语句 | `statements < 100` | **仅在独立 statement collector 可用后启用**；在此之前 case 状态为 blocked，不得用 regions 代替 |

每个 case 的源文件和测试文件都应包含一个简短的 `why` 注释或同名 descriptor 字段，说明故意未覆盖点。不得通过 `#[cfg]`、`#[ignore]`、编译失败或跳过测试制造“未覆盖”；测试必须成功编译并真实运行，只让目标代码路径保持未执行。

### 4.3 fixture 自检的结果规则

S6-03 可以提供 `--fixture <dir>` 或等价的内部 self-test 入口，但正常 CI 命令不得自动改用 fixture。自检至少要证明：

1. `all-covered` 返回 0；
2. 每个 `*-missing` case 返回非 0，且 JSON 中指定 metric 的 `percent < threshold`；
3. 将 case 的测试补齐后再运行返回 0（证明失败来自覆盖缺口，而不是工具/编译错误）；
4. 报告明确区分 `coverage_failed`、`metric_unavailable`、`tool_unavailable` 和 `fixture_invalid`。

fixture 自检不能通过临时改写 `.coverage-thresholds.json`、传入低于 100 的阈值或忽略某个 metric 来获得绿灯。

## 5. S6-03 runner 输入/输出与退出契约

### 5.1 输入

无参数命令只读取以下输入：

1. `.coverage-thresholds.json` 的 `thresholds.lines/branches/functions/statements`；
2. `Cargo.toml` 和 `Cargo.lock`；
3. 固定的 native Desktop target/features policy；
4. 选定 coverage tool 的可执行文件与版本；
5. 可选的 `CARGO_TARGET_DIR` 和报告输出路径。阈值不能由环境变量、命令行或 fixture 覆盖。

threshold JSON 缺少四个键、不是有限的 0–100 数字、或解析失败时，runner 应报 `threshold_config_invalid` 并返回非零。不得自动回退到 `package.json`、README 或硬编码的 100。

### 5.2 机器可读输出

runner 至少生成一份 JSON（stdout 可同时输出人类摘要），格式如下：

```json
{
  "schema": "sollin.rust-coverage.v1",
  "status": "pass | coverage_failed | blocked | setup_failed",
  "tool": {"name": "cargo-llvm-cov", "version": "<actual>"},
  "target": {"triple": "<actual>", "features": ["desktop"], "cfg": ["..."]},
  "scope": {
    "include": ["src/**/*.rs"],
    "exclude": ["tests/**", "docs/coverage/fixtures/**", "target/**"]
  },
  "metrics": {
    "lines": {"covered": 0, "total": 0, "percent": 0, "threshold": 100, "status": "pass | fail"},
    "branches": {"covered": 0, "total": 0, "percent": 0, "threshold": 100, "status": "pass | fail"},
    "functions": {"covered": 0, "total": 0, "percent": 0, "threshold": 100, "status": "pass | fail"},
    "statements": {"status": "available | unavailable", "covered": 0, "total": 0, "percent": 0, "threshold": 100, "reason": "..."}
  },
  "excluded_cfg": [],
  "blockers": []
}
```

`regions` 若出现在原始 tool report，只能复制到诊断字段并注明 `diagnostic_only: true`；不得出现在 `metrics.statements`。四项均 `available` 且各自 `percent >= threshold` 时 `status=pass`、退出码为 0。任一 metric 低于门槛时 `status=coverage_failed`；工具、collector、target 或阈值不可用时 `status=blocked/setup_failed` 并退出非零。

### 5.3 人类摘要与错误定位

失败输出必须列出 metric、`covered/total/percent/threshold`、target/features、工具版本和恢复动作。例如 statements 不可用时应明确写“没有 source-level statement collector；LLVM regions 未计入 statements”，而不是输出 100%。编译、测试或报告解析失败要保留原始错误上下文；不能把工具失败转换成 coverage 通过。

## 6. S6-03 实现检查表

- [x] 从 `.coverage-thresholds.json` 读取四项阈值，不修改 threshold 值。
- [x] 检查可信 coverage instrument 并记录版本；工具缺失时返回 `tool_unavailable`。
- [ ] 分别读取 line/branch/function records；不把 regions 计作 statements。
- [x] 语句 collector 未完成时 fail closed，输出 exact blocker。
- [x] 固定 native Desktop target/features；报告记录 target、cfg 和 source filters。
- [x] 保持 WASM/Windows/macOS 未测 cfg 的显式记录，不把 native 结果冒充跨平台 coverage。
- [x] 添加 `all-covered`、四个 `*-missing` fixture 与静态 schema/fixture 自检；真实覆盖断言仍被工具/collector blocker 阻断。
- [x] 区分 coverage failure、metric/tool unavailable、fixture invalid 和 setup failure 的状态/退出码。
- [ ] CI 接线由 `build-release` owner 另行完成；本任务只更新 enforcement command，不修改四项 threshold 值。

本机无 Cargo LLVM coverage runner 或 grcov 时，默认命令返回 `status=blocked`, `error_code=tool_unavailable`，并报告需安装可信工具的恢复动作。若工具可用但 source-level collector 仍缺失，则返回 `error_code=metric_unavailable`，明确声明 LLVM regions 未作为 statements 计算。`bash scripts/rust-coverage-gate.sh --self-test` 是不触发 Cargo 的阈值/schema 检查入口，不会把任何 fixture 标成覆盖通过。

