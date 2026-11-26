use crate::io::BufferReader;
use crate::format::RecordType;
use crate::error::{Result, XlsbError};
use bytes::Bytes;

#[derive(Debug, Clone)]
pub enum CellValue {
    Text(String),
    Number(f64),
    Bool(bool),
    #[allow(dead_code)]
    Blank,
}

#[derive(Debug, Clone)]
pub struct CellInfo {
    pub row: u32,
    pub col: u32,
    pub value: CellValue,
    pub style_index: u32,
}

#[derive(Debug, Clone)]
pub struct MergeCell {
    pub row_first: u32,
    pub row_last: u32,
    pub col_first: u32,
    pub col_last: u32,
}

pub struct SheetParser {
    pub cells: Vec<CellInfo>,
    pub merges: Vec<MergeCell>,
    pub max_row: u32,
    pub max_col: u32,
}

impl SheetParser {
    /// 跳过记录尾部，`size` 是记录声明长度，`consumed` 是已读取的固定字段长度。
    ///
    /// 使用 `checked_sub` 避免畸形输入（例如 `size = 0/1`）在 debug 下 panic、
    /// 或在 release 下回绕成巨大值后继续 `skip`。
    fn skip_record_tail(reader: &mut BufferReader, size: u32, consumed: u32) -> Result<()> {
        let tail = size.checked_sub(consumed).ok_or_else(|| {
            XlsbError::InvalidFormat(format!(
                "record size {} is smaller than minimum {} bytes",
                size, consumed
            ))
        })?;
        reader.skip(tail as usize)
    }

    pub fn parse(data: &[u8], sst_strings: &[&str]) -> Self {
        let result = Self::parse_with_reader(Bytes::copy_from_slice(data), sst_strings);
        result.unwrap_or_else(|_| Self {
            cells: Vec::new(),
            merges: Vec::new(),
            max_row: 0,
            max_col: 0,
        })
    }
    
    fn parse_with_reader(data: Bytes, sst_strings: &[&str]) -> Result<Self> {
        let mut reader = BufferReader::new(data);
        let mut cells = Vec::with_capacity(256);
        let mut merges = Vec::with_capacity(16);
        let mut max_row = 0u32;
        let mut max_col = 0u32;
        
        while reader.has_remaining() {
            let record_type_code = reader.read_varint()?;
            let size = reader.read_varsize()?;
            
            let record_type = RecordType::from_u32(record_type_code);
            
            match record_type {
                Some(RecordType::BrtRowHdr) => {
                    let row = reader.read_u32_le()?;
                    max_row = max_row.max(row);
                    Self::skip_record_tail(&mut reader, size, 4)?;
                }
                
                Some(RecordType::BrtCellBlank) => {
                    let col = reader.read_u32_le()?;
                    let _style_index = reader.read_u32_le()?;
                    Self::skip_record_tail(&mut reader, size, 8)?;
                    
                    max_col = max_col.max(col);
                }
                
                Some(RecordType::BrtCellRk) => {
                    let col = reader.read_u32_le()?;
                    let style_index = reader.read_u32_le()?;
                    let rk_bytes = reader.read_u32_le()?;
                    
                    max_col = max_col.max(col);
                    
                    let value = Self::decode_rk(rk_bytes);
                    cells.push(CellInfo {
                        row: max_row,
                        col,
                        value: CellValue::Number(value),
                        style_index,
                    });
                }
                
                Some(RecordType::BrtCellReal) => {
                    let col = reader.read_u32_le()?;
                    let style_index = reader.read_u32_le()?;
                    let value = reader.read_f64_le()?;
                    
                    max_col = max_col.max(col);
                    cells.push(CellInfo {
                        row: max_row,
                        col,
                        value: CellValue::Number(value),
                        style_index,
                    });
                }
                
                Some(RecordType::BrtCellBool) => {
                    let col = reader.read_u32_le()?;
                    let style_index = reader.read_u32_le()?;
                    let bool_value = reader.read_u8()?;
                    Self::skip_record_tail(&mut reader, size, 9)?;
                    
                    max_col = max_col.max(col);
                    cells.push(CellInfo {
                        row: max_row,
                        col,
                        value: CellValue::Bool(bool_value != 0),
                        style_index,
                    });
                }
                
                Some(RecordType::BrtCellIsst) => {
                    let col = reader.read_u32_le()?;
                    let style_index = reader.read_u32_le()?;
                    let sst_index = reader.read_u32_le()?;
                    Self::skip_record_tail(&mut reader, size, 12)?;
                    
                    max_col = max_col.max(col);
                    
                    let text = sst_strings.get(sst_index as usize)
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    
                    cells.push(CellInfo {
                        row: max_row,
                        col,
                        value: CellValue::Text(text),
                        style_index,
                    });
                }
                
                Some(RecordType::BrtCellSt) => {
                    let col = reader.read_u32_le()?;
                    let style_index = reader.read_u32_le()?;
                    
                    reader.skip(1)?;
                    let char_count = reader.read_u32_le()? as usize;
                    // 复用安全路径：先 checked_mul + 边界校验，再分配。
                    // 畸形 char_count（如 0xFFFFFFFF）会返回 BufferOverflow，而不是尝试巨额分配。
                    let text = reader.read_utf16_le_string(char_count)?;
                    
                    max_col = max_col.max(col);
                    cells.push(CellInfo {
                        row: max_row,
                        col,
                        value: CellValue::Text(text),
                        style_index,
                    });
                }
                
                Some(RecordType::BrtMergeCell) => {
                    let row_first = reader.read_u32_le()?;
                    let row_last = reader.read_u32_le()?;
                    let col_first = reader.read_u32_le()?;
                    let col_last = reader.read_u32_le()?;
                    
                    merges.push(MergeCell {
                        row_first,
                        row_last,
                        col_first,
                        col_last,
                    });
                    
                    max_row = max_row.max(row_last);
                    max_col = max_col.max(col_last);
                }
                
                Some(RecordType::BrtEndSheetData) => {
                    break;
                }
                
                _ => {
                    reader.skip(size as usize)?;
                }
            }
        }
        
        Ok(Self {
            cells,
            merges,
            max_row,
            max_col,
        })
    }
    
    fn decode_rk(rk: u32) -> f64 {
        let is_int = (rk & 0x02) != 0;
        let div_100 = (rk & 0x01) != 0;
        
        if is_int {
            let value = ((rk as i32) >> 2) as f64;
            if div_100 {
                value / 100.0
            } else {
                value
            }
        } else {
            let bits = ((rk as u64 & 0xFFFFFFFC) as u64) << 32;
            let value = f64::from_bits(bits);
            if div_100 {
                value / 100.0
            } else {
                value
            }
        }
    }
    
    pub fn get_cells(&self) -> &[CellInfo] {
        &self.cells
    }
    
    pub fn get_merges(&self) -> &[MergeCell] {
        &self.merges
    }
    
    pub fn find_text_cell(&self, marker: &str) -> Option<(u32, u32)> {
        for cell in &self.cells {
            if let CellValue::Text(text) = &cell.value {
                if text == marker {
                    return Some((cell.row, cell.col));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::BufferWriter;

    fn record(record_type: RecordType, size: u32, payload: &[u8]) -> Bytes {
        let mut writer = BufferWriter::new(64);
        writer.write_varint(record_type.to_u32());
        writer.write_varsize(size);
        writer.write_bytes(payload);
        writer.freeze()
    }

    #[test]
    fn row_hdr_size_zero_returns_error() {
        // 声明 size=0，但负载仍提供 4 字节行号，用于触发 checked_sub。
        let data = record(RecordType::BrtRowHdr, 0, &[0, 0, 0, 0]);
        let err = SheetParser::parse_with_reader(data, &[])
            .err()
            .expect("expected parse error");
        assert!(matches!(err, XlsbError::InvalidFormat(_)));
    }

    #[test]
    fn row_hdr_size_one_returns_error() {
        let data = record(RecordType::BrtRowHdr, 1, &[0, 0, 0, 0]);
        let err = SheetParser::parse_with_reader(data, &[])
            .err()
            .expect("expected parse error");
        assert!(matches!(err, XlsbError::InvalidFormat(_)));
    }

    #[test]
    fn cell_bool_too_short_returns_error() {
        let data = record(RecordType::BrtCellBool, 8, &[0; 9]);
        let err = SheetParser::parse_with_reader(data, &[])
            .err()
            .expect("expected parse error");
        assert!(matches!(err, XlsbError::InvalidFormat(_)));
    }

    #[test]
    fn cell_st_huge_char_count_returns_error() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&0u32.to_le_bytes()); // col
        payload.extend_from_slice(&0u32.to_le_bytes()); // style
        payload.push(0); // flag（与现有解析路径保持一致）
        payload.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // char_count
        let data = record(RecordType::BrtCellSt, payload.len() as u32, &payload);

        let err = SheetParser::parse_with_reader(data, &[])
            .err()
            .expect("expected parse error");
        assert!(matches!(err, XlsbError::BufferOverflow { .. }));
    }

    #[test]
    fn cell_st_valid_text_is_read() {
        let text = "ab";
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u32.to_le_bytes()); // col
        payload.extend_from_slice(&0u32.to_le_bytes()); // style
        payload.push(0);
        payload.extend_from_slice(&(text.encode_utf16().count() as u32).to_le_bytes());
        for unit in text.encode_utf16() {
            payload.extend_from_slice(&unit.to_le_bytes());
        }
        let data = record(RecordType::BrtCellSt, payload.len() as u32, &payload);

        let parser = SheetParser::parse_with_reader(data, &[]).unwrap();
        assert_eq!(parser.cells.len(), 1);
        match &parser.cells[0].value {
            CellValue::Text(value) => assert_eq!(value, text),
            other => panic!("unexpected value: {:?}", other),
        }
    }
}