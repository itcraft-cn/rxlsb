**中文** | [English](README_en.md)

# rxlsb - Rust高性能XLSB文件读写库

纯Rust实现的Excel XLSB（二进制）格式读写库，提供卓越的性能。

> **线程模型（重要）**：本库是**单线程库**，库内无锁、无内部线程池。`XlsbWriter` / `XlsbReader` 的读写方法需要 `&mut self`，请每个线程使用独立实例；并行写入时输出到不同文件。文中性能数据均为**单线程**测量结果。

## 设计定位

本库的出发点始终明确：**做高性能的数据输出（写入）**。读取最初只是为了读模板；但读一旦做了，高性能读也就顺理成章地成为同一内核的自然延伸。

站在这个窄应用视角看，XLSX 其实并不需要——XLSB 已经非常能打。

## 聚焦场景

本库的适用范围只有两类场景，其余不做承诺。

**一、数据导出。** 把内存中的数据，或来自数据库游标、文件、消息流的数据写成 XLSB。特征是行数大、列数固定、样式少，对耗时与内存敏感。对应能力：批量写入、流式写入、压缩级别可调、行列上限策略。

**二、基于模板的数据导出。** 业务方在 Excel/WPS 里维护模板，模板带表头、样式、合并单元格与固定列宽；代码只在约定位置填数，其余内容原样保留。对应能力：读取模板、坐标填充、标记填充、流式填充。

不服务的场景：公式计算、图表、图片、条件格式、数据透视、宏/VBA、服务端交互式编辑。它们需要公式引擎、绘图模型或运行时解释器，与"把数据搬进文件"是两种产品。

判据很简单：需求是"生成一张给人看、或再回到 Excel 里加工的表"，本库合适；需求是"在服务端读写任意 Excel 文件并保留全部特性"，应选择完整实现。

## 核心特性

- **高性能**: 写入200K行/秒，读取2.3M行/秒，全面超过Java jxlsb
- **零拷贝**: 基于Bytes架构，最小化内存复制
- **流式API**: 支持批量写入、分页读取、流式处理
- **模板填充**: 支持基于模板的数据填充
- **类型安全**: Rust类型系统保证，无运行时错误
- **数字格式**: 百分比、货币、千分位、日期、时间、负数标红
- **自定义格式**: 灵活的自定义数字格式支持
- **行列上限策略**: 16384 列 × 1048576 行，`Error` / `Cut` 可选
- **压缩级别可调**: ZIP 压缩 0-9，默认 6（体积与速度均衡）
- **压缩后端可选**: 默认 `zlib-ng`（C 后端，速度优先）；纯 Rust 场景可关闭默认特性改用 `miniz_oxide`

## 性能对比

| 操作 | rxlsb (Rust) | jxlsb (Java) | 提升 |
|------|-------------|-------------|------|
| 流式写 | 201K/s | 137K/s | **+46%** |
| 分页写 | 190K/s | 111K/s | **+71%** |
| 流式读 | 2.3M/s | 1.95M/s | **+18%** |
| 分页读 | 31K/s | 10K/s | **+210%** |

## 快速开始

### 写入XLSB文件

```rust
use rxlsb::{XlsbWriter, CellData};
use std::path::PathBuf;

let path = PathBuf::from("output.xlsb");
let mut writer = XlsbWriter::builder().path(&path).build().unwrap();

writer.write_batch("Sheet1", |row, col| {
    match col {
        0 => CellData::text(format!("Name-{}", row)),
        1 => CellData::number(row as f64),
        _ => CellData::blank(),
    }
}, 10000, 5).unwrap();

writer.close().unwrap();
```

### 数字格式

```rust
use rxlsb::CellData;

// 百分比：12.30%
let cell = CellData::percentage(0.123);

// 千分位：-1,234.56
let cell = CellData::number_with_comma(-1234.56);

// 负数标红：-500.00（显示为红色）
let cell = CellData::number_negative_red(-500.0);

// 货币：￥1,234.56
let cell = CellData::currency(1234.56);

// 日期：5/1/2026 10:40
let cell = CellData::date_from_timestamp(1714560000);

// 时间：10:40:00
let cell = CellData::time(1714560000);

// 自定义格式
let cell = CellData::number_with_format(123.45, "#,##0.00");
```

### 读取XLSB文件

```rust
use rxlsb::{XlsbReader, CellData};
use std::path::PathBuf;

let path = PathBuf::from("output.xlsb");
let mut reader = XlsbReader::builder().path(&path).build().unwrap();

// 流式读取
reader.for_each_row(0, |row_idx, cells| {
    println!("Row {}: {} cells", row_idx, cells.len());
}).unwrap();

// 分页读取
let rows = reader.read_rows(0, 0, 1000).unwrap();
println!("Read {} rows", rows.len());
```

## 安装

添加到 `Cargo.toml`:

```toml
[dependencies]
rxlsb = "0.5"
```

## API概览

### CellData数据类型

```rust
pub enum CellData {
    Text(String),               // 文本字符串
    Number(f64),                // 数值（IEEE 754双精度）
    NumberWithFormat(f64, String), // 带格式的数值
    Date(DateTime<Utc>),        // 日期时间
    DateWithFormat(i64, String), // 带格式的日期
    Bool(bool),                 // 布尔值
    Blank,                      // 空单元格
    Error(CellError),           // 错误值（#DIV/0!、#VALUE!等）
}
```

### 写入API

- `write_batch`: 批量写入整个sheet，适合中小数据量
- `start_sheet / write_rows / end_sheet`: 流式写入，适合大数据量
- `set_overflow / OverflowBehavior`: 全局行列溢出策略（`Error` 报错 / `Cut` 截断），每次写入开始时快照
- `XlsbWriterBuilder::compression_level`: ZIP 压缩级别 0-9，默认 6

### 压缩后端

- **默认 `zlib-ng`**：通过 C 版 zlib-ng 获得更高压缩吞吐，代价是引入 `flate2`/zlib-ng 依赖与 C 工具链。级别 6 下体积与 miniz_oxide 基本一致，速度快约 2.7 倍。
- **纯 Rust `miniz_oxide`**：关闭默认特性即可，零 C 依赖、跨平台更简单，但压缩较慢：

```toml
[dependencies]
rxlsb = { version = "0.5", default-features = false }
```

- 选型建议：服务端/桌面端追求速度用默认 `zlib-ng`；WASM、交叉编译或要求纯 Rust 依赖树时用 `miniz_oxide`。

### 读取API

- `for_each_row`: 流式读取逐行处理，适合大数据量
- `read_rows`: 分页读取批量数据，适合分页展示

## WPS/Excel兼容性

rxlsb已通过WPS Office和Microsoft Excel完整验证：

- ✅ **100%兼容**: 所有生成的文件在WPS/Excel中正确打开
- ✅ **格式显示**: 数字格式（百分比、货币、日期、时间）正确显示
- ✅ **流式API**: 流式API生成的文件与批量API质量一致
- ✅ **大文件**: 10,000+行文件流畅打开
- ✅ **多sheet**: 多个工作表正确切换
- ✅ **空白单元格**: 空白单元格正确处理（无显示问题）

测试验证文件（位于 `/tmp/`）：
- minimal_one.xlsb（1行×1列）
- test_stream_api.xlsb（100行×4列）
- verify_formats.xlsb（100行×8列，多种格式）
- stream_large.xlsb（5000行）
- verify_large.xlsb（10,000行）

## 架构设计

- **第1层**: IO层 - BufferReader/BufferWriter（零拷贝Bytes）
- **第2层**: 容器层 - ZIP容器读写器
- **第3层**: 格式层 - BIFF12格式序列化/反序列化
- **第4层**: API层 - XlsbReader/XlsbWriter/TemplateFiller

## 项目状态

- ✅ 核心读写功能完整
- ✅ 模板填充支持
- ✅ 数字格式支持（百分比、货币、日期、时间、自定义）
- ✅ WPS/Excel兼容性100%验证通过
- ✅ 所有测试通过
- ✅ 性能优化（全面超过Java jxlsb）
- ✅ API文档完整
- ✅ 流式API完整测试（start/write/end）
- ✅ BIFF12格式正确实现
- 🚧 公式单元格支持（计划于 0.6.0 及之后版本）
- 🚧 富文本单元格支持
- 🚧 图表支持

## 相关项目

- [jxlsb](https://github.com/itcraft-cn/jxlsb) - Java实现
- [cxlsb](https://github.com/itcraft-cn/cxlsb) - ANSI C实现
- [jsxlsb](https://github.com/itcraft-cn/jsxlsb) - Node.js实现

## 许可证

Apache License 2.0，详见 [LICENSE](LICENSE)。

## 贡献指南

欢迎贡献代码！提交PR前请阅读贡献指南。

## 相关文档

- [使用手册](MANUAL.md) — 安装、构建、API 用法与示例
- [变更日志](CHANGELOG.md) — 版本历史
