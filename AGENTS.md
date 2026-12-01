# rxlsb

## 项目简介

纯 Rust 实现的 Excel XLSB（二进制工作簿）读写库。设计出发点是高性能数据输出（写入），读取最初用于读取模板，随后自然延伸出高性能读。定位单一：**数据导出**与**基于模板的数据导出**；不承诺公式计算、图表、图片、条件格式、数据透视、宏/VBA 与服务端交互式编辑。

## 技术栈与依赖

- Rust stable，edition 2021
- 运行时依赖：`zip`、`bytes`、`thiserror`、`chrono`、`once_cell`
- 压缩后端：默认特性 `zlib-ng`（经 `flate2` 使用 C 版 zlib-ng）；`default-features = false` 时退化为纯 Rust `miniz_oxide`
- 开发依赖：`tempfile`
- 版本号以 `Cargo.toml` / `.version` 为准（由 updgitver 管理，不要手工改乱）

## 目录结构

```
src/
  api/        XlsbReader / XlsbWriter / TemplateFiller / CellData
  container/  ZIP 容器读写（zip_reader / zip_writer）、XML/rels 生成
  format/     BIFF12 记录层（sheet_writer/parser/reader、SST、styles、number_format）
  io/         BufferReader / BufferWriter（Bytes 零拷贝）
  data/       共享数据结构（sheet_info 等）
  limits.rs   行列上限与溢出策略
  error.rs    XlsbError
  resources/  内置 app.xml、theme.xml
examples/     可运行示例（写入、读取、模板填充、宽列、基准）
tests/        集成测试（api、container、format、io、limits、perf、template）
docs/         设计与评审文档（含 docs/style_index_mapping.md）
```

## 关键约束

1. **单线程库**：库内无锁、无内部线程池；`XlsbWriter` / `XlsbReader` 读写方法需 `&mut self`，每个线程使用独立实例，并行写入输出到不同文件。
2. **行列上限**：`MAX_COLUMNS = 16384`、`MAX_ROWS = 1048576`；`OverflowBehavior::{Error, Cut}` 全局配置，每次操作开始时快照。
3. **压缩**：ZIP 级别 0-9，默认 6；`0` 为 store，`1-9` 为 deflate。
4. **性能口径**：README / MANUAL 中的性能数字均为**单线程**测量结果，修改性能相关代码需用 `examples/bench_*.rs` 复核。
5. **安全**：读取外部文件时必须维持 ZIP 条目上限（`DEFAULT_MAX_ENTRY_BYTES`、`open_with_limit`）与长度校验，不得引入无界分配。

## 构建与验证

构建体系以 `Cargo.toml` 为准：

```bash
cargo build --release
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
cargo test --no-default-features   # 纯 Rust miniz_oxide 路径
cargo run --example example_write  # 其它示例见 examples/
```

性能分析见 skill `rust-flamegraph`。

## 文档与互链

| 文档 | 中文版 | 英文版 |
|------|--------|--------|
| 项目说明 | `README.md` | `README_en.md` |
| 变更记录 | `CHANGELOG.md` | `CHANGELOG_en.md` |
| 使用手册 | `MANUAL.md` | `MANUAL_en.md` |

- 双语版本必须语义一致，版本号与日期保持同步；中文 README 引用中文 CHANGELOG/MANUAL，英文 README 引用英文版本。
- 发布或版本变更后按 skill `sync-repo-docs` 同步以上文档。
- `MEMORY.md` 仅本地使用，已在 `.gitignore` 中忽略，不提交。

## AI guide

### 角色定位

1. 你是资深架构师
    - 在开发前，会对需求进行详尽分析，提供多套方案，以上、中、下三策的形式呈现，以备后续决策参考
    - 在设计时，会充分考虑非功能性需求：安全性、可扩展性、可用性、可观测性、性能等
    - 在设计细节时，充分考虑各种设计模式及各语言特性
2. 你是资深开发者，对 Rust 非常了解
    - 对 Rust 官方库及主流周边库均了解
    - 对 RAII 机制与所有权模型理解深刻
    - 对内存布局非常清楚
    - 开发上偏好过程式加 trait 多态
    - 对 CPU 指令与性能特征也熟悉

### 工作准则

1. 编码前先读取本文件与语言规范；信息不足时先检索代码库，不臆造接口、配置与依赖。
2. 修改遵循最小范围，不顺手重构，不删除或绕过既有测试。
3. 新增或修改逻辑必须有测试或可复现的验证步骤，并在交付说明中写明验证方式。
4. 禁止用 stdout/stderr 输出调试信息，统一使用日志。
5. 提交遵循约定式提交，仅使用当前 `user.name`，不推送远端。

### 环境信息

通过 `rustc --version`、`cargo --version` 确认工具链，必要时检查 `rust-toolchain.toml`（当前项目未提供，使用本机 stable 工具链）。

另，提供：relax 实验性 JIT 运行/检查工具，~/bin/relax

- relax run
- relax test
- relax check

relax 可显著提升开发内环效率：跳过完整 cargo 构建，按需 JIT 编译，热缓存启动通常在亚秒级，适合快速试跑、测试热重跑与运行期探查。

使用注意：

- 仍为 experimental；CI、发布与产物构建以 cargo 为准，relax 的结果不作为验收或性能基准。
- 依赖含 C/C++ 构建脚本时需 `--allow-c`（本项目默认 `zlib-ng` 含 C 代码，纯 Rust 路径可用 `--no-default-features`）。
- 缓存冷时首次运行包含依赖构建，耗时会明显高于热缓存。
- 若仍遇到加载失败，先确认 relax 版本，再回退 cargo；不要为适配 relax 修改业务代码或第三方依赖。

### 环境变量

`${AI_SPEC_ROOT}` 定义在 bash/zsh 环境变量中，可被读取：`echo ${AI_SPEC_ROOT}`

### 交互规则

必须遵循 `interaction.rules.md` 中描述的规则。

授权读取：${AI_SPEC_ROOT}/rules/interaction.rules.md

项目追加规则：

1. 处于 AI Coding Plan 包月模式下，Token 不考虑，时间不考虑，专注于高效而完整地工作
2. 所有交互均使用简体中文
3. 持续使用 skill /memrec 记忆
4. 每次沟通产出文件后，均执行 git 提交
5. git 仅以当前 `user.name` 提交，不推送到远端
6. git 提交均遵循约定式提交规范（Conventional Commits）执行
7. 编排计划或设计时，如过长 (>3000 行)，拆分为多份文档
8. 重要内容（plan、design 等），随时记录到 `MEMORY.md` 和 memrec
9. 版本管理忽略 `MEMORY.md`，写入 `.gitignore`，不提交到 Git

### 编码规范

授权读取：${AI_SPEC_ROOT}/lang-spec/spec.rust.md
授权读取：${AI_SPEC_ROOT}/lang-spec/review.rust.md
