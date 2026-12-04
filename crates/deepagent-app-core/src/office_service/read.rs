//! Model reads preserve completeness metadata independently of UI preview caps.
use super::*;
use calamine::{open_workbook_auto, Reader};
use serde::Serialize;

const MAX_READ_BYTES: usize = 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct OfficeSheetRead {
    pub name: String,
    /// One-based Excel row at which the used range begins.
    pub range_start_row: u32,
    pub total_rows: usize,
    pub offset: usize,
    pub returned_rows: usize,
    pub next_offset: Option<usize>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct OfficeReadResult {
    pub path: String,
    pub text: String,
    pub truncated: bool,
    pub message: Option<String>,
    pub sheets: Vec<OfficeSheetRead>,
}

impl OfficeService {
    pub fn read_document(
        &self,
        path: &str,
        sheet: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<OfficeReadResult> {
        if !(1..=1000).contains(&limit) {
            return Err(CoreError::invalid(
                "Office row limit must be between 1 and 1000",
            ));
        }
        let metadata = self.preview.get_metadata(path)?;
        if metadata.size_bytes > crate::file_preview_service::MAX_FILE_BYTES {
            return Err(CoreError::invalid(
                "file is too large for Office reading (64 MiB limit)",
            ));
        }
        if metadata.kind != "xlsx" {
            if sheet.is_some() || offset != 0 || limit != 200 {
                return Err(CoreError::invalid(
                    "sheet/offset/limit are supported only for spreadsheets",
                ));
            }
            let preview = self.preview.extract_text(path)?;
            return Ok(OfficeReadResult {
                path: path.into(),
                text: preview.text.unwrap_or_default(),
                truncated: preview.truncated,
                message: preview.message,
                sheets: vec![],
            });
        }
        let mut workbook = open_workbook_auto(path)
            .map_err(|e| CoreError::other(format!("open workbook '{path}': {e}")))?;
        let names = workbook.sheet_names().to_owned();
        if sheet.is_some_and(|name| !names.iter().any(|item| item == name)) {
            return Err(CoreError::invalid(
                "spreadsheet sheet not found; use an exact returned sheet name",
            ));
        }
        let mut result = OfficeReadResult {
            path: path.into(),
            text: String::new(),
            truncated: false,
            message: None,
            sheets: vec![],
        };
        for name in names
            .into_iter()
            .filter(|name| sheet.is_none_or(|selected| selected == name))
        {
            let range = workbook
                .worksheet_range(&name)
                .map_err(|e| CoreError::other(format!("read sheet '{name}': {e}")))?;
            let total_rows = range.height();
            let start = range.start().map_or(1, |(row, _)| row + 1);
            let heading = format!("# {name}\n");
            if result.text.len() + heading.len() > MAX_READ_BYTES {
                return Err(CoreError::invalid(
                    "workbook metadata exceeds read budget; select one sheet",
                ));
            }
            result.text.push_str(&heading);
            let mut returned_rows = 0;
            for row in range.rows().skip(offset).take(limit) {
                let line = row
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\t");
                if result.text.len() + line.len() + 1 > MAX_READ_BYTES {
                    if returned_rows == 0 {
                        return Err(CoreError::invalid("spreadsheet page exceeds text budget; select one sheet or reduce the row range"));
                    }
                    break;
                }
                result.text.push_str(&line);
                result.text.push('\n');
                returned_rows += 1;
            }
            let end = offset.saturating_add(returned_rows).min(total_rows);
            let truncated = end < total_rows;
            result.truncated |= truncated;
            result.sheets.push(OfficeSheetRead {
                name,
                range_start_row: start,
                total_rows,
                offset,
                returned_rows,
                next_offset: truncated.then_some(end),
                truncated,
            });
        }
        if result.truncated {
            result.message = Some("Partial spreadsheet data: continue each truncated sheet with its next_offset before analyzing the full workbook.".into());
        }
        Ok(result)
    }
}
