use crate::error::{Result, XlsbError};
use bytes::Bytes;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

/// 单个 ZIP 条目解压后的默认上限（1 GiB）。
///
/// 该上限用于抵御 zip bomb 与伪造“未压缩长度”的恶意文件：任何条目的
/// 声明长度或实际解压字节数超过此值都会返回 [`XlsbError::LimitExceeded`]，
/// 而不是无界分配内存。
pub const DEFAULT_MAX_ENTRY_BYTES: u64 = 1024 * 1024 * 1024;

/// 预分配容量上限。即便条目声明长度合法，也先只分配这么多，边读边增长，
/// 避免声明长度与实际内容严重不符时的一次性大分配。
const MAX_INITIAL_CAPACITY: usize = 8 * 1024 * 1024;

pub struct XlsbContainerReader {
    archive: ZipArchive<File>,
    max_entry_bytes: u64,
}

impl XlsbContainerReader {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_limit(path, DEFAULT_MAX_ENTRY_BYTES)
    }

    /// 以自定义的单条目解压上限打开归档。
    pub fn open_with_limit(path: &Path, max_entry_bytes: u64) -> Result<Self> {
        let file = File::open(path)?;
        let archive = ZipArchive::new(file)?;
        Ok(Self {
            archive,
            max_entry_bytes,
        })
    }

    #[allow(dead_code)]
    pub fn max_entry_bytes(&self) -> u64 {
        self.max_entry_bytes
    }

    #[allow(dead_code)]
    pub fn set_max_entry_bytes(&mut self, max_entry_bytes: u64) {
        self.max_entry_bytes = max_entry_bytes;
    }

    pub fn has_entry(&mut self, name: &str) -> bool {
        self.archive.by_name(name).is_ok()
    }

    pub fn read_entry(&mut self, name: &str) -> Result<Bytes> {
        let limit = self.max_entry_bytes;
        self.read_entry_with_limit(name, limit)
    }

    /// 读取条目，并同时校验声明长度与实际解压字节数。
    ///
    /// - 声明长度超过 `max_bytes`：立即返回 `LimitExceeded`，不分配内存。
    /// - 实际解压超过 `max_bytes`：通过 `take(max + 1)` 截断并返回 `LimitExceeded`，
    ///   不会继续消耗内存。
    pub fn read_entry_with_limit(&mut self, name: &str, max_bytes: u64) -> Result<Bytes> {
        let mut file = self.archive.by_name(name)?;
        let declared = file.size();
        if declared > max_bytes {
            return Err(XlsbError::LimitExceeded {
                dimension: "zip entry uncompressed bytes",
                requested: usize::try_from(declared).unwrap_or(usize::MAX),
                limit: usize::try_from(max_bytes).unwrap_or(usize::MAX),
            });
        }

        let initial_capacity = usize::try_from(declared)
            .unwrap_or(usize::MAX)
            .min(MAX_INITIAL_CAPACITY);
        let mut buffer = Vec::with_capacity(initial_capacity);

        let mut limited = (&mut file).take(max_bytes.saturating_add(1));
        let written = std::io::copy(&mut limited, &mut buffer)?;
        if written > max_bytes {
            return Err(XlsbError::LimitExceeded {
                dimension: "zip entry uncompressed bytes",
                requested: usize::try_from(written).unwrap_or(usize::MAX),
                limit: usize::try_from(max_bytes).unwrap_or(usize::MAX),
            });
        }

        Ok(Bytes::from(buffer))
    }

    pub fn get_workbook_data(&mut self) -> Result<Bytes> {
        self.read_entry("xl/workbook.bin")
    }

    #[allow(dead_code)]
    pub fn get_styles_data(&mut self) -> Result<Bytes> {
        self.read_entry("xl/styles.bin")
    }

    pub fn get_sst_data(&mut self) -> Result<Option<Bytes>> {
        if self.has_entry("xl/sharedStrings.bin") {
            self.read_entry("xl/sharedStrings.bin").map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn get_sheet_data(&mut self, sheet_idx: usize) -> Result<Bytes> {
        let name = format!("xl/worksheets/sheet{}.bin", sheet_idx + 1);
        self.read_entry(&name)
    }

    #[allow(dead_code)]
    pub fn entry_names(&self) -> Vec<String> {
        self.archive.file_names().map(|s| s.to_string()).collect()
    }

    #[allow(dead_code)]
    pub fn entry_count(&self) -> usize {
        self.archive.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::FileOptions, CompressionMethod, ZipWriter};

    fn make_zip(entry: &str, payload: &[u8]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = ZipWriter::new(file.reopen().unwrap());
        zip.start_file(
            entry,
            FileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(payload).unwrap();
        zip.finish().unwrap();
        file
    }

    #[test]
    fn rejects_declared_size_over_limit() {
        let file = make_zip("xl/workbook.bin", b"hello");
        let mut reader = XlsbContainerReader::open_with_limit(file.path(), 4).unwrap();
        let err = reader.read_entry("xl/workbook.bin").unwrap_err();
        assert!(matches!(
            err,
            XlsbError::LimitExceeded {
                dimension: "zip entry uncompressed bytes",
                ..
            }
        ));
    }

    #[test]
    fn rejects_actual_bytes_over_limit() {
        // 伪造中央目录：把未压缩长度改得比实际内容小，使声明长度通过校验，
        // 但实际仍解压出更多字节，验证累计读取上限同样生效。
        let file = make_zip("xl/worksheets/sheet1.bin", &[0u8; 64]);
        let path = file.path().to_path_buf();
        let mut data = std::fs::read(&path).unwrap();
        let cd = data
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
            .expect("central directory header");
        data[cd + 24..cd + 28].copy_from_slice(&4u32.to_le_bytes());
        std::fs::write(&path, &data).unwrap();

        let mut reader = XlsbContainerReader::open_with_limit(&path, 16).unwrap();
        let result = reader.read_entry("xl/worksheets/sheet1.bin");
        assert!(
            matches!(&result, Err(XlsbError::LimitExceeded { .. })),
            "expected LimitExceeded, got {:?}",
            result
        );
    }

    #[test]
    fn rejects_forged_central_directory_size() {
        // 手工把中央目录中的“未压缩长度”改成 2 GiB，实际内容只有 5 字节。
        let file = make_zip("xl/workbook.bin", b"hello");
        let path = file.path().to_path_buf();
        let mut data = std::fs::read(&path).unwrap();

        // 查找中央目录文件头签名 PK\x01\x02。
        let cd = data
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
            .expect("central directory header");
        // 中央目录头 offset 24 为 uncompressed size。
        data[cd + 24..cd + 28].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        std::fs::write(&path, &data).unwrap();

        let mut reader = XlsbContainerReader::open(&path).unwrap();
        let err = reader.read_entry("xl/workbook.bin").unwrap_err();
        assert!(matches!(
            err,
            XlsbError::LimitExceeded {
                requested: 2_147_483_648,
                ..
            }
        ));
    }

    #[test]
    fn reads_normal_entry() {
        let file = make_zip("xl/workbook.bin", b"hello");
        let mut reader = XlsbContainerReader::open(file.path()).unwrap();
        assert_eq!(&reader.read_entry("xl/workbook.bin").unwrap()[..], b"hello");
    }
}
