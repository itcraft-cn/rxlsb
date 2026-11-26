use crate::io::BufferReader;
use crate::format::{RecordType, SstTable};
use crate::api::{CellData, RowHandler};
use crate::error::Result;
use bytes::Bytes;

pub struct SheetReader<'a> {
    reader: BufferReader,
    sst: Option<&'a SstTable>,
}

impl<'a> SheetReader<'a> {
    pub fn new(data: Bytes, sst: Option<&'a SstTable>) -> Self {
        Self {
            reader: BufferReader::new(data),
            sst,
        }
    }

    /// 从指定字节偏移开始解析（用于分页续读）。
    pub fn new_at(data: Bytes, offset: usize, sst: Option<&'a SstTable>) -> Self {
        let mut reader = BufferReader::new(data);
        reader.set_position(offset);
        Self { reader, sst }
    }
    
    pub fn for_each_row(&mut self, mut handler: impl RowHandler) -> Result<()> {
        let mut current_row: u32 = 0;
        let mut cells: Vec<CellData> = vec![];
        
        while self.reader.has_remaining() {
            let record_type_code = self.reader.read_varint()?;
            let size = self.reader.read_varsize()?;
            
            let record_type = RecordType::from_u32(record_type_code);
            
            match record_type {
                Some(RecordType::BrtRowHdr) => {
                    if size < 17 {
                        return Err(crate::error::XlsbError::InvalidFormat(
                            format!("BrtRowHdr has invalid size: {}", size)
                        ));
                    }
                    if !cells.is_empty() {
                        handler.on_row(current_row as usize, &cells);
                        cells.clear();
                    }
                    current_row = self.reader.read_u32_le()?;
                    self.reader.skip(size as usize - 4)?;
                }
                
                Some(RecordType::BrtCellReal) => {
                    let _col = self.reader.read_u32_le()?;
                    self.reader.skip(4)?;
                    let value = self.reader.read_f64_le()?;
                    cells.push(CellData::number(value));
                }
                
                Some(RecordType::BrtCellRk) => {
                    let _col = self.reader.read_u32_le()?;
                    self.reader.skip(4)?;
                    let rk_bytes = self.reader.read_u32_le()?;
                    let value = Self::decode_rk(rk_bytes);
                    cells.push(CellData::number(value));
                }
                
                Some(RecordType::BrtCellSt) => {
                    let _col = self.reader.read_u32_le()?;
                    self.reader.skip(4)?;
                    let text = self.reader.read_wide_string_u32()?;
                    cells.push(CellData::text(text));
                }
                
                Some(RecordType::BrtCellIsst) => {
                    let _col = self.reader.read_u32_le()?;
                    self.reader.skip(4)?;
                    let sst_idx = self.reader.read_u32_le()?;
                    let text = self.sst.and_then(|s| s.get_string(sst_idx))
                        .unwrap_or("");
                    cells.push(CellData::text(text));
                }
                
                Some(RecordType::BrtCellBool) => {
                    let _col = self.reader.read_u32_le()?;
                    self.reader.skip(4)?;
                    let value = self.reader.read_u8()? != 0;
                    cells.push(CellData::bool(value));
                }
                
                Some(RecordType::BrtCellBlank) => {
                    self.reader.skip(8)?;
                    cells.push(CellData::blank());
                }
                
                Some(RecordType::BrtEndSheetData) => {
                    if !cells.is_empty() {
                        handler.on_row(current_row as usize, &cells);
                    }
                    break;
                }
                
                _ => {
                    self.reader.skip(size as usize)?;
                }
            }
        }
        
        Ok(())
    }
    
    pub fn read_rows(&mut self, start_row: usize, row_count: usize) -> Result<Vec<Vec<CellData>>> {
        let (rows, _) = self.read_rows_at(start_row, row_count)?;
        Ok(rows)
    }

    /// 从当前游标位置读取 [start_row, start_row + row_count)。
    ///
    /// 遇到第一个 row >= end_row 的行头时暂停并回退到该行头起点，
    /// 返回 `(行数据, 下一行头字节偏移)`；下一轮可从该偏移继续，
    /// 因此顺序分页不会重复扫描已读记录。
    pub fn read_rows_at(&mut self, start_row: usize, row_count: usize) -> Result<(Vec<Vec<CellData>>, usize)> {
        let end_row = start_row + row_count;
        let mut result: Vec<Vec<CellData>> = Vec::with_capacity(row_count.min(4096));
        let mut cells: Vec<CellData> = Vec::with_capacity(16);
        let mut in_range = false;
        
        while self.reader.has_remaining() {
            let record_start = self.reader.position();
            let record_type_code = self.reader.read_varint()?;
            let size = self.reader.read_varsize()?;
            
            let record_type = RecordType::from_u32(record_type_code);
            
            match record_type {
                Some(RecordType::BrtRowHdr) => {
                    if size < 17 {
                        return Err(crate::error::XlsbError::InvalidFormat(
                            format!("BrtRowHdr has invalid size: {}", size)
                        ));
                    }
                    
                    let row_idx = self.reader.read_u32_le()? as usize;
                    self.reader.skip(size as usize - 4)?;
                    
                    if in_range && !cells.is_empty() {
                        result.push(cells);
                        cells = Vec::with_capacity(16);
                    }
                    
                    if row_idx >= end_row {
                        self.reader.set_position(record_start);
                        return Ok((result, record_start));
                    }
                    
                    in_range = row_idx >= start_row;
                }
                
                Some(RecordType::BrtCellReal) => {
                    if in_range {
                        let _col = self.reader.read_u32_le()?;
                        self.reader.skip(4)?;
                        let value = self.reader.read_f64_le()?;
                        cells.push(CellData::number(value));
                    } else {
                        self.reader.skip(size as usize)?;
                    }
                }
                
                Some(RecordType::BrtCellRk) => {
                    if in_range {
                        let _col = self.reader.read_u32_le()?;
                        self.reader.skip(4)?;
                        let rk_bytes = self.reader.read_u32_le()?;
                        cells.push(CellData::number(Self::decode_rk(rk_bytes)));
                    } else {
                        self.reader.skip(size as usize)?;
                    }
                }
                
                Some(RecordType::BrtCellSt) => {
                    if in_range {
                        let _col = self.reader.read_u32_le()?;
                        self.reader.skip(4)?;
                        let text = self.reader.read_wide_string_u32()?;
                        cells.push(CellData::text(text));
                    } else {
                        self.reader.skip(size as usize)?;
                    }
                }
                
                Some(RecordType::BrtCellIsst) => {
                    if in_range {
                        let _col = self.reader.read_u32_le()?;
                        self.reader.skip(4)?;
                        let sst_idx = self.reader.read_u32_le()?;
                        let text = self.sst.and_then(|s| s.get_string(sst_idx))
                            .unwrap_or("");
                        cells.push(CellData::text(text));
                    } else {
                        self.reader.skip(size as usize)?;
                    }
                }
                
                Some(RecordType::BrtCellBool) => {
                    if in_range {
                        let _col = self.reader.read_u32_le()?;
                        self.reader.skip(4)?;
                        let value = self.reader.read_u8()? != 0;
                        cells.push(CellData::bool(value));
                    } else {
                        self.reader.skip(size as usize)?;
                    }
                }
                
                Some(RecordType::BrtCellBlank) => {
                    if in_range {
                        self.reader.skip(8)?;
                        cells.push(CellData::blank());
                    } else {
                        self.reader.skip(size as usize)?;
                    }
                }
                
                Some(RecordType::BrtEndSheetData) => {
                    if in_range && !cells.is_empty() {
                        result.push(cells);
                    }
                    return Ok((result, self.reader.position()));
                }
                
                _ => {
                    self.reader.skip(size as usize)?;
                }
            }
        }
        
        Ok((result, self.reader.position()))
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
}