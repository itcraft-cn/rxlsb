[中文](CHANGELOG.md) | **English**

# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- None yet

## [0.5.0] - 2026-12-01

### Added

- **`zlib-ng` compression backend enabled by default**: `default = ["zlib-ng"]`, using the
  C zlib-ng implementation for higher compression throughput; use `default-features = false`
  to return to a pure-Rust `miniz_oxide` dependency tree
- ZIP entry safety limits on the read path:
  - New public constant `DEFAULT_MAX_ENTRY_BYTES` (1 GiB) plus
    `XlsbContainerReader::open_with_limit` / `read_entry_with_limit`
  - Declared and actual decompressed sizes are both validated, with a `take` guard
    against zip bombs and forged lengths

### Changed

- **Default compression level raised from 1 to 6** (balanced size/speed); still overridable
  via `XlsbWriterBuilder::compression_level` / `XlsbWriter::set_compression_level`
- `[profile.release]` now enables `lto = "thin"` and `codegen-units = 1`
- Docs: clarified the **single-threaded model** (no internal locks or thread pool; all
  performance numbers are single-threaded) and documented the two focused use cases
  (data export and template-based export)

### Fixed

- **Security (review report P0-1..P0-4)**:
  - P0-1: ZIP entry reads now enforce declared/actual dual limits plus a `take` guard
    against zip bombs
  - P0-2: `sheet_parser` record lengths use `checked_sub` consistently; malformed sizes
    return `InvalidFormat`
  - P0-3: `BrtCellSt` reuses `read_utf16_le_string` and validates `char_count` before allocating
  - P0-4: zero-row/zero-column fills become no-ops; all `start + count - 1` use saturating math
  - Added regression tests for malicious ZIPs, `size = 0/1`, `char_count = 0xFFFFFFFF`,
    and zero-row fills
- **Dates**: Excel serials in the 1900-01-01..1900-02-28 range are shifted by one day to
  match Excel's 1900 leap-year convention (the nonexistent 1900-02-29); fixed in both
  `SheetWriter` and `TemplateFiller`

### Performance

- String reads now decode UTF-16 **directly**: ASCII single-byte fast path, surrogate-pair
  validation, and a single `String` allocation instead of a `Vec<u16>` intermediate; lone
  surrogates are rejected
- Paginated reads reuse the byte-offset cursor so sequential pages no longer rescan rows
  already consumed; result and row buffers are pre-allocated
- Streaming reads reuse the row buffer, cutting per-row allocations
- Release builds use thin LTO and `codegen-units = 1` for better cross-crate inlining

## [0.4.0] - 2026-11-09

### Added

- **Row/column overflow policy** (global, settable at any time; snapshotted at the
  start of each write so changes only affect later operations):
  - `set_column_overflow` / `set_row_overflow` configure columns/rows separately;
    `set_overflow` sets both at once; per-dimension last-write-wins
  - `OverflowBehavior::{Error, Cut}`; `Cut` clamps to the limit, `Error` returns
    `XlsbError::LimitExceeded`
  - Constants `MAX_COLUMNS = 16384`, `MAX_ROWS = 1048576`
  - Implemented via an internal `OverflowPolicy` trait with `ErrorPolicy` / `CutPolicy`;
    each write selects an impl based on the current config
  - Resolution lives at the low-level `SheetWriter`/`SheetLimits`, uniformly covering
    `write_batch`, `write_batch_owned`, `start_sheet`/`write_rows`, and **template
    filling** (`TemplateFiller`)
- New `examples/wide_cols.rs` (>1024 columns, error/cut demo) and `tests/limits_test.rs`

### Changed

- Documentation: added "Design Positioning" section
- Version: 0.4.0
- **Default deflate level is now 1 (speed-first)**: matches mainstream spreadsheet
  libraries; file size is on par with peers at the same level. Use
  `XlsbWriterBuilder::compression_level(6)` or `XlsbWriter::set_compression_level(6)`
  for smaller files
- New writer compression-level configuration:
  `XlsbWriterBuilder::compression_level(i32)` and
  `XlsbWriter::set_compression_level(i32)`

### Fixed

- Fixed `BrtCellBool` reading: skip the flags byte (desync after flags were added)
- **RK encoding now uses the standard integer form** `(n as u32) << 2 | 0x02`: the old
  implementation took the high 32 bits of the f64 directly, whose low 2 bits can be non-zero
  for large integers (e.g. `536870911`), making decoders misread fInt/fX100
- Read test data column 4 changed from blank to a real value (aligned with
  skip-blank-cell semantics)

### Performance

- ZIP output uses the `zip` crate + `BufWriter` (256 KiB); **no custom ZIP writer**
- New optional `zlib-ng` feature (C backend): pure Rust (miniz_oxide) by default;
  `cargo build --features zlib-ng` switches to the faster C deflate
- SST serialization: single UTF-16 pass with a reused scratch buffer, removing
  per-string `Vec<u16>` allocation
- `write_batch` reserves SST capacity to avoid rehash/reallocation
- SST now uses move-storage + FNV-1a hash index (one allocation per unique value,
  no `Arc` overhead)
- SST supports chunked streaming writes (flush every 64 KiB) to reduce intermediate
  buffering
- SST uses an **ASCII fast-path UTF-8 → UTF-16 encoder (u64 batching)**, avoiding `encode_utf16`
  iterator overhead
- SST dedup index uses an **identity hasher** (keys are already FNV-1a digests, so no
  second SipHash)
- Streaming write now encodes row records incrementally: `write_rows` appends
  encoded rows directly instead of buffering the whole `Vec<Vec<CellData>>`
- Streaming `start_sheet` writes the prologue immediately and records the dimension
  offset; `end_sheet` only patches `last_row` and appends the epilogue, removing the
  final whole-buffer copy
- Cells and row headers use fixed-length single-`put_slice` encoding, removing
  many per-field bounds checks
- Sheet serialization moves the buffer out instead of copying
- Read: SST deserialization now does one bounds check and decodes directly from a
  byte slice, removing per-code-unit reads
- Read: `read_wide_string_u32` reuses the same batched decoding path
- Read benchmark (8000 rows × 8 cols, min): read_rows 4.83→4.67 ms, for_each 4.37→4.20 ms
- Measured (5000 rows × 7 cols, same-run peer benchmark):
  - default pure Rust, deflate 1: batch 3.9 ms (peer 5.5 ms), streaming 4.1 ms (peer 4.5 ms)
  - with `zlib-ng`, deflate 6: batch 9.1 ms (peer 12.9 ms), streaming 9.5 ms (peer 9.3 ms)
  - output slightly smaller than peer; lower total allocation (6.2/6.6 MiB vs 6.8/7.3 MiB)


## [0.3.0] - 2026-05-07

### Added

- **Streaming API complete testing suite**:
  - `start_sheet / write_rows / end_sheet` fully tested
  - Verified 100% compatibility with batch API
  - Multi-sheet streaming support tested
  - Batch append mode tested (seamless concatenation)
  - Large data streaming tested (5000 rows)

- **Comprehensive test examples**:
  - `minimal_one.rs`: Minimal single-cell test (1×1)
  - `test_stream_api.rs`: Streaming API vs batch API comparison
  - `streaming_full_test.rs`: Full streaming test suite
  - `gen_verify.rs`: Complete verification file generator

### Fixed

- **Critical: WPS/Excel compatibility issues** ( [#issue](https://github.com/itcraft-cn/rxlsb/issues) )
  - Fixed BrtWsFmtInfo RecordType value (229 → 485)
  - Fixed cell structure: iStyleRef (3 bytes) + flags (1 byte)
  - Fixed BrtCellRk encoding for integer optimization
  - Fixed blank cell handling: skip blank cells (matches jxlsb behavior)

- **BIFF12 format corrections**:
  - BrtWsFmtInfo record type now correctly set to 485
  - Cell records use proper structure: column(4) + iStyleRef(3) + flags(1)
  - RK encoding for integers within [-536870912, 536870911] range
  - Blank cells no longer generate BrtCellBlank records

### Performance

- **File size optimization**: Blank cells skipped, reducing file size
- **Integer optimization**: BrtCellRk (12 bytes) instead of BrtCellReal (16 bytes)
- **No performance regression**: All operations maintain high throughput

### Tests

- **WPS verification**: All generated files verified in WPS Office
  - minimal_one.xlsb (1×1) ✓
  - minimal.xlsb (10×4) ✓
  - test_stream_api.xlsb (100×4) ✓
  - verify_basic.xlsb (50×5) ✓
  - verify_formats.xlsb (100×8) ✓
  - verify_streaming.xlsb (200×4) ✓
  - verify_large.xlsb (10,000×4) ✓
  - stream_single.xlsb (100×4) ✓
  - stream_multi.xlsb (3 sheets) ✓
  - stream_batch.xlsb (300 rows) ✓
  - stream_large.xlsb (5000×4) ✓

- **API consistency verification**:
  - stream_api_test.xlsb == batch_api_test.xlsb (hex identical)
  - Streaming API produces same quality files as batch API

### Technical Details

- **BrtWsFmtInfo correction**:
  - Old: RecordType = 229 (incorrect)
  - New: RecordType = 485 (matches MS-XLSB spec 2.4.823)

- **Cell structure correction**:
  - Old: column(4) + style(4) = 8 bytes (incorrect)
  - New: column(4) + iStyleRef(3) + flags(1) = 8 bytes (correct)

- **RK encoding support**:
  - Range: [-536870912, 536870911] (±2^29)
  - Encoding: IEEE 754 double high 32 bits
  - Record: BrtCellRk (12 bytes) vs BrtCellReal (16 bytes)

- **Blank cell optimization**:
  - jxlsb behavior: Skip blank cells, no record generated
  - rxlsb now matches: Blank cells not written
  - Benefit: File size reduction, WPS compatibility

### Migration Guide (0.2.0 → 0.3.0)

**No breaking changes**: All 0.2.0 API still works

**New test examples**:
```bash
# Minimal test
cargo run --example minimal_one

# Streaming API test
cargo run --example test_stream_api

# Full verification
cargo run --example gen_verify
cargo run --example streaming_full_test
```

**Verified files**:
- All generated files now open correctly in WPS/Excel
- Format display verified: percentage, currency, date, time
- Large files tested: 5,000 and 10,000 rows

### Documentation

- Updated README_en.md with WPS compatibility section
- Updated README.md with verification details
- Added test example documentation

## [0.2.0] - 2026-05-01

### Added

- **Number format support**: Complete implementation of cell number formats
  - Percentage (0.00%)
  - Currency (￥#,##0.00)
  - Thousand separator (#,##0.00)
  - Negative numbers with red color (#,##0.00;[Red]-#,##0.00)
  - Date format (m/d/yy h:mm)
  - Time format (h:mm:ss)
  - Custom format support (ifmt 164+)

- **CellData API extensions**:
  - `CellData::percentage(value)` - Percentage cells
  - `CellData::percentage_with_decimals(value, decimals)` - Custom decimal percentage
  - `CellData::number_with_comma(value)` - Thousand separator
  - `CellData::number_negative_red(value)` - Negative numbers in red
  - `CellData::currency(value)` - Currency format (￥ symbol)
  - `CellData::currency_with_symbol(value, symbol)` - Custom currency symbol
  - `CellData::number_with_format(value, format)` - Custom number format
  - `CellData::date_from_timestamp(timestamp)` - Date from Unix timestamp
  - `CellData::date_with_format(timestamp, format)` - Custom date format
  - `CellData::time(timestamp)` - Time format
  - `CellData::time_with_format(timestamp, format)` - Custom time format

- **NumberFormatRegistry**: Manages built-in (0-22) and custom (164+) format IDs
  - Automatic built-in format recognition
  - Sequential custom format ID allocation
  - Format string deduplication

- **StylesRegistry**: Dynamic style XF management
  - Automatic style registration
  - Format reuse optimization
  - Correct styleIndex mapping mechanism

- **Documentation**:
  - `docs/style_index_mapping.md`: Complete styleIndex mapping mechanism documentation
  - Built-in format ID reference (0-22)
  - Custom format ID allocation strategy

- **Tools**:
  - `tools/verify_style_index.py`: Python script to verify styleIndex mapping in XLSB files

### Fixed

- **Critical: styleIndex mapping mechanism**
  - Discovered Excel/WPS auto +1 mapping: styles[i] → XF[i+1]
  - `get_style_id_for_format` returns styles list index (not i+1)
  - Verified with format_test.xlsb and format_test2.xlsb
  - All format columns display correctly in WPS

- **Date format correction**:
  - `date_from_timestamp` uses "m/d/yy h:mm" (ifmt=22) instead of "mm-dd-yy" (ifmt=14)
  - Matches jxlsb default date format

- **NumberFormatRegistry built-in format recognition**:
  - "m/d/yy h:mm" → ifmt=22 (built-in, not 164)
  - "h:mm:ss" → ifmt=21 (built-in, not 164)
  - Prevents unnecessary custom format allocation

### Performance

- No performance regression
- Format registration: O(n) lookup, O(1) append
- Style reuse: Format deduplication reduces XF count

### Tests

- Added format_test.rs example (matches jxlsb NumberFormatTest)
- Added format_test2.rs example (verifies generalization)
- All formats verified in WPS:
  - Percentage, currency, thousand separator ✓
  - Negative red, date, time ✓
  - Different column order, different format combinations ✓

### Technical Details

- **XF Structure**:
  - XF[0]: BrtBeginXFs (cell XF, ixf=0xffff)
  - XF[1+]: BrtBeginStyles (style XF, ixf=0x0000)
  - styles[i] → BrtBeginStyles[i] → XF[i+1]

- **styleIndex Mapping** (Critical discovery):
  - cell.styleIndex = styles list index (0-based)
  - Excel/WPS auto +1 → global XF index
  - Implementation: return i, NOT i+1

- **Format ID Allocation**:
  - Built-in formats: 0-22 (Excel predefined)
  - Custom formats: 164+ (sequential allocation)
  - Built-in format strings return built-in IDs, not custom IDs

### Known Issues

- Formula cells not supported yet (planned for 0.3.0)
- Rich text cells not supported yet
- Charts not supported yet
- Cell font, fill, border customization not supported (basic styles only)

### Migration Guide (0.1.0 → 0.2.0)

**New API**:
```rust
// Number formats
CellData::percentage(0.123)              // 12.30%
CellData::number_with_comma(-1234.56)    // -1,234.56
CellData::number_negative_red(-500.0)    // -500.00 (red)
CellData::currency(1234.56)              // ￥1,234.56

// Date/Time formats
CellData::date_from_timestamp(1714560000)  // 5/1/2026 10:40
CellData::time(1714560000)                  // 10:40:00
```

**No breaking changes**: All 0.1.0 API still works

## [0.1.0] - 2026-04-30

### Added

- Initial release of rxlsb
- Core read/write functionality for XLSB files
- `XlsbReader` with stream and paginated read modes
- `XlsbWriter` with batch and stream write modes
- `TemplateFiller` for template-based data filling
- `CellData` types: Text, Number, Date, Bool, Blank, Error
- Zero-copy Bytes-based architecture
- ZIP container with Deflated compression
- BIFF12 format implementation
- SST (Shared String Table) support
- Performance benchmark (1M rows test)

### Performance

- Stream write: 201K rows/sec (+46% vs jxlsb)
- Batch write: 190K rows/sec (+71% vs jxlsb)
- Stream read: 2.3M rows/sec (+18% vs jxlsb)
- Paginated read: 31K rows/sec (+210% vs jxlsb)

### Fixed

- BrtCellSt inline string format: VarInt → u32_le format
- ZIP compression: Stored → Deflated (file size reduced from 220MB to 31MB)
- Sheet cache for paginated read (10x performance improvement)
- Cells clone elimination (zero-copy optimization)

### Documentation

- Module-level documentation with performance comparison
- API documentation for CellData, XlsbReader, XlsbWriter
- Code examples in documentation
- README_en.md and README.md with quick start guides

### Tests

- 9 tests passing (features_test: 6, template_test: 3)
- 0 compilation warnings
- All dead_code warnings resolved with #[allow(dead_code)]

### Known Issues

- Formula cells not supported yet
- Rich text cells not supported yet
- Charts not supported yet

## Future Plans

### [0.6.0] - Planned

- Formula cell support
- Rich text cell support
- Advanced cell styles (font, color, alignment, fill, border)
- Chart support
- Pivot table support
- Auto-filter support
- Conditional formatting

## Version History Summary

| Version | Date | Key Features |
|---------|------|--------------|
| 0.1.0 | 2026-04-30 | Initial release, core read/write, template filling |
| 0.2.0 | 2026-05-01 | Number formats (percentage, currency, date, time), styleIndex mapping |
| 0.3.0 | 2026-05-07 | WPS/Excel 100% compatibility, BIFF12 format fixes, streaming API complete |
| 0.4.0 | 2026-11-09 | Row/column limits, compression level, read/write performance, WPS fixes |
| 0.5.0 | 2026-12-01 | Default zlib-ng and level 6, ZIP safety limits, direct UTF-16 decode, 1900 date fix |