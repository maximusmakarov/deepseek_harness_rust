#![forbid(unsafe_code)]
//! Office document tools: read and create docx/xlsx/pptx.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use async_trait::async_trait;
use calamine::{Data, Reader, open_workbook_auto};
use dshr_tools::{Tool, ToolCtx, ToolError, ToolOutcome};
use quick_xml::Reader as XmlReader;
use quick_xml::events::Event;
use serde_json::{Value, json};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum OfficeError {
    #[error("office I/O: {0}")]
    Io(String),

    #[error("unsupported office format: {0}")]
    Unsupported(String),

    #[error("office parse: {0}")]
    Parse(String),

    #[error("office write: {0}")]
    Write(String),
}

#[must_use]
pub fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub fn read_text(path: &Path) -> Result<String, OfficeError> {
    match extension(path).as_str() {
        "docx" => read_docx(path),
        "xlsx" | "xls" | "ods" => read_xlsx(path),
        "pptx" => read_pptx(path),
        other => Err(OfficeError::Unsupported(other.to_owned())),
    }
}

pub fn read_docx(path: &Path) -> Result<String, OfficeError> {
    let file = File::open(path).map_err(|error| OfficeError::Io(error.to_string()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| OfficeError::Parse(error.to_string()))?;
    let mut document = archive
        .by_name("word/document.xml")
        .map_err(|error| OfficeError::Parse(format!("word/document.xml: {error}")))?;
    let mut xml = String::new();
    document
        .read_to_string(&mut xml)
        .map_err(|error| OfficeError::Io(error.to_string()))?;

    let mut reader = XmlReader::from_str(&xml);
    reader.config_mut().trim_text(false);
    let mut in_text = false;
    let mut line = String::new();
    let mut output = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.name().as_ref() == "w:t" => in_text = true,
            Ok(Event::End(event)) if event.name().as_ref() == "w:t" => in_text = false,
            Ok(Event::Text(text)) if in_text => {
                line.push_str(text.as_ref());
            }
            Ok(Event::End(event)) if event.name().as_ref() == "w:p" => {
                output.push_str(line.trim());
                output.push('\n');
                line.clear();
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(OfficeError::Parse(error.to_string())),
            _ => {}
        }
    }
    Ok(output)
}

pub fn read_xlsx(path: &Path) -> Result<String, OfficeError> {
    let mut workbook =
        open_workbook_auto(path).map_err(|error| OfficeError::Parse(error.to_string()))?;
    let mut output = String::new();
    for name in workbook.sheet_names().to_owned() {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| OfficeError::Parse(error.to_string()))?;
        output.push_str(&format!("## {name}\n"));
        for row in range.rows() {
            let cells = row.iter().map(cell_text).collect::<Vec<_>>().join("\t");
            if !cells.trim().is_empty() {
                output.push_str(&cells);
                output.push('\n');
            }
        }
    }
    Ok(output)
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(value) => value.clone(),
        Data::Float(value) => value.to_string(),
        Data::Int(value) => value.to_string(),
        Data::Bool(value) => value.to_string(),
        Data::DateTime(value) => value.to_string(),
        Data::DateTimeIso(value) => value.clone(),
        Data::DurationIso(value) => value.clone(),
        Data::Error(value) => format!("#{value:?}"),
    }
}

pub fn read_pptx(path: &Path) -> Result<String, OfficeError> {
    let file = File::open(path).map_err(|error| OfficeError::Io(error.to_string()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| OfficeError::Parse(error.to_string()))?;
    let mut slides = archive
        .file_names()
        .filter_map(|name| name.ok())
        .filter_map(|name| slide_number(&name).map(|number| (number, name.into_owned())))
        .collect::<Vec<_>>();
    slides.sort_by_key(|(number, _)| *number);

    let mut output = String::new();
    for (number, name) in slides {
        let mut entry = archive
            .by_name(&name)
            .map_err(|error| OfficeError::Parse(error.to_string()))?;
        let mut xml = String::new();
        entry
            .read_to_string(&mut xml)
            .map_err(|error| OfficeError::Io(error.to_string()))?;
        output.push_str(&format!("## Slide {number}\n"));
        output.push_str(&pptx_text(&xml)?);
    }
    Ok(output)
}

fn slide_number(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("ppt/slides/slide")?;
    let number = rest.strip_suffix(".xml")?;
    number.parse().ok()
}

fn pptx_text(xml: &str) -> Result<String, OfficeError> {
    let mut reader = XmlReader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut in_text = false;
    let mut line = String::new();
    let mut output = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.name().as_ref() == "a:t" => in_text = true,
            Ok(Event::End(event)) if event.name().as_ref() == "a:t" => in_text = false,
            Ok(Event::Text(text)) if in_text => line.push_str(text.as_ref()),
            Ok(Event::End(event)) if event.name().as_ref() == "a:p" => {
                if !line.trim().is_empty() {
                    output.push_str(line.trim());
                    output.push('\n');
                }
                line.clear();
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(OfficeError::Parse(error.to_string())),
            _ => {}
        }
    }
    Ok(output)
}

pub fn create_docx(path: &Path, title: &str, paragraphs: &[String]) -> Result<(), OfficeError> {
    let mut body = String::new();
    if !title.trim().is_empty() {
        body.push_str(&docx_paragraph(title, true));
    }
    for paragraph in paragraphs {
        body.push_str(&docx_paragraph(paragraph, false));
    }
    body.push_str(r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>"#);
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

    let file = create_file(path)?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in [
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("word/document.xml", document.as_bytes()),
    ] {
        writer
            .start_file(name, options)
            .map_err(|error| OfficeError::Write(error.to_string()))?;
        std::io::Write::write_all(&mut writer, data)
            .map_err(|error| OfficeError::Write(error.to_string()))?;
    }
    writer
        .finish()
        .map_err(|error| OfficeError::Write(error.to_string()))?;
    Ok(())
}

fn docx_paragraph(text: &str, bold: bool) -> String {
    let run_properties = if bold { r#"<w:rPr><w:b/></w:rPr>"# } else { "" };
    format!(
        r#"<w:p><w:r>{run_properties}<w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        quick_xml::escape::escape(text)
    )
}

pub fn create_xlsx(path: &Path, sheets: &[(String, Vec<Vec<String>>)]) -> Result<(), OfficeError> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    for (name, rows) in sheets {
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name(name)
            .map_err(|error| OfficeError::Write(error.to_string()))?;
        for (row_index, row) in rows.iter().enumerate() {
            for (column_index, value) in row.iter().enumerate() {
                worksheet
                    .write_string(row_index as u32, column_index as u16, value)
                    .map_err(|error| OfficeError::Write(error.to_string()))?;
            }
        }
    }
    workbook
        .save(path)
        .map_err(|error| OfficeError::Write(error.to_string()))
}

pub fn create_pptx(
    path: &Path,
    title: &str,
    slides: &[(String, Vec<String>)],
) -> Result<(), OfficeError> {
    let mut template = zip::ZipArchive::new(std::io::Cursor::new(DEFAULT_PPTX))
        .map_err(|error| OfficeError::Parse(error.to_string()))?;
    let mut entries = std::collections::BTreeMap::new();
    let names = template
        .file_names()
        .filter_map(|name| name.ok().map(std::borrow::Cow::into_owned))
        .collect::<Vec<_>>();
    for name in names {
        let mut entry = template
            .by_name(&name)
            .map_err(|error| OfficeError::Parse(error.to_string()))?;
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| OfficeError::Io(error.to_string()))?;
        entries.insert(name, bytes);
    }

    let mut texts = Vec::new();
    if !title.trim().is_empty() {
        texts.push(title.to_owned());
    }
    for (heading, bullets) in slides {
        let mut text = heading.clone();
        for bullet in bullets {
            text.push('\n');
            text.push_str(bullet);
        }
        texts.push(text);
    }
    if texts.is_empty() {
        texts.push(String::new());
    }

    let count = texts.len();
    for (index, text) in texts.iter().enumerate() {
        let number = index + 1;
        entries.insert(
            format!("ppt/slides/slide{number}.xml"),
            slide_xml(text).into_bytes(),
        );
        entries.insert(
            format!("ppt/slides/_rels/slide{number}.xml.rels"),
            slide_rels().as_bytes().to_vec(),
        );
    }

    let content_types = String::from_utf8(
        entries
            .remove("[Content_Types].xml")
            .ok_or_else(|| OfficeError::Parse("template has no [Content_Types].xml".into()))?,
    )
    .map_err(|error| OfficeError::Parse(error.to_string()))?;
    entries.insert(
        "[Content_Types].xml".into(),
        add_slide_content_types(&content_types, count).into_bytes(),
    );

    let presentation = String::from_utf8(
        entries
            .remove("ppt/presentation.xml")
            .ok_or_else(|| OfficeError::Parse("template has no presentation.xml".into()))?,
    )
    .map_err(|error| OfficeError::Parse(error.to_string()))?;
    entries.insert(
        "ppt/presentation.xml".into(),
        add_slide_ids(&presentation, count).into_bytes(),
    );

    let rels = String::from_utf8(
        entries
            .remove("ppt/_rels/presentation.xml.rels")
            .ok_or_else(|| OfficeError::Parse("template has no presentation rels".into()))?,
    )
    .map_err(|error| OfficeError::Parse(error.to_string()))?;
    entries.insert(
        "ppt/_rels/presentation.xml.rels".into(),
        add_slide_rels(&rels, count).into_bytes(),
    );

    let file = create_file(path)?;
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer
            .start_file(name, options)
            .map_err(|error| OfficeError::Write(error.to_string()))?;
        std::io::Write::write_all(&mut writer, &bytes)
            .map_err(|error| OfficeError::Write(error.to_string()))?;
    }
    writer
        .finish()
        .map_err(|error| OfficeError::Write(error.to_string()))?;
    Ok(())
}

const DEFAULT_PPTX: &[u8] = include_bytes!("../assets/default.pptx");

fn slide_xml(text: &str) -> String {
    let mut paragraphs = String::new();
    for line in text.lines() {
        paragraphs.push_str(&format!(
            r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p>"#,
            quick_xml::escape::escape(line)
        ));
    }
    if paragraphs.is_empty() {
        paragraphs.push_str(r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#);
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="2" name="Content"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="609600" y="609600"/><a:ext cx="7315200" cy="5029200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{paragraphs}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

fn slide_rels() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#
}

fn add_slide_content_types(xml: &str, count: usize) -> String {
    let mut overrides = String::new();
    for number in 1..=count {
        overrides.push_str(&format!(
            r#"<Override PartName="/ppt/slides/slide{number}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        ));
    }
    xml.replacen("</Types>", &format!("{overrides}</Types>"), 1)
}

fn add_slide_ids(xml: &str, count: usize) -> String {
    let mut ids = String::from("<p:sldIdLst>");
    for number in 1..=count {
        ids.push_str(&format!(
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            255 + number,
            100 + number
        ));
    }
    ids.push_str("</p:sldIdLst>");
    xml.replacen(
        "</p:sldMasterIdLst>",
        &format!("</p:sldMasterIdLst>{ids}"),
        1,
    )
}

fn add_slide_rels(xml: &str, count: usize) -> String {
    let mut rels = String::new();
    for number in 1..=count {
        rels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{number}.xml"/>"#,
            100 + number
        ));
    }
    xml.replacen("</Relationships>", &format!("{rels}</Relationships>"), 1)
}

fn create_file(path: &Path) -> Result<File, OfficeError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| OfficeError::Io(error.to_string()))?;
    }
    File::create(path).map_err(|error| OfficeError::Io(error.to_string()))
}

fn path_arg(ctx: &ToolCtx, args: &Value) -> Result<std::path::PathBuf, ToolError> {
    let path = args["path"]
        .as_str()
        .ok_or_else(|| ToolError::InvalidArgs("path is required".into()))?;
    Ok(dshr_tools::resolve_path(&ctx.cwd, path))
}

pub struct OfficeReadTool;

#[async_trait]
impl Tool for OfficeReadTool {
    fn name(&self) -> &str {
        "office_read"
    }

    fn description(&self) -> &str {
        "Read text from a docx, xlsx, or pptx file."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["path"],
            "additionalProperties": false,
            "properties": {"path": {"type": "string", "minLength": 1}}
        })
    }

    async fn execute(&self, ctx: &ToolCtx, args: Value) -> Result<ToolOutcome, ToolError> {
        let path = path_arg(ctx, &args)?;
        let text = read_text(&path).map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(ToolOutcome::text(if text.trim().is_empty() {
            "(empty document)".to_owned()
        } else {
            text
        }))
    }
}

pub struct OfficeCreateDocxTool;

#[async_trait]
impl Tool for OfficeCreateDocxTool {
    fn name(&self) -> &str {
        "office_create_docx"
    }

    fn description(&self) -> &str {
        "Create a docx document with a title and paragraphs."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["path"],
            "additionalProperties": false,
            "properties": {
                "path": {"type": "string", "minLength": 1},
                "title": {"type": "string"},
                "paragraphs": {"type": "array", "items": {"type": "string"}}
            }
        })
    }

    async fn execute(&self, ctx: &ToolCtx, args: Value) -> Result<ToolOutcome, ToolError> {
        let path = path_arg(ctx, &args)?;
        let title = args["title"].as_str().unwrap_or("");
        let paragraphs = string_array(&args["paragraphs"]);
        create_docx(&path, title, &paragraphs)
            .map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(ToolOutcome::text(format!("created {}", path.display())))
    }
}

pub struct OfficeCreateXlsxTool;

#[async_trait]
impl Tool for OfficeCreateXlsxTool {
    fn name(&self) -> &str {
        "office_create_xlsx"
    }

    fn description(&self) -> &str {
        "Create an xlsx workbook from named sheets of string rows."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["path", "sheets"],
            "additionalProperties": false,
            "properties": {
                "path": {"type": "string", "minLength": 1},
                "sheets": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "required": ["name", "rows"],
                        "additionalProperties": false,
                        "properties": {
                            "name": {"type": "string", "minLength": 1},
                            "rows": {
                                "type": "array",
                                "items": {"type": "array", "items": {"type": "string"}}
                            }
                        }
                    }
                }
            }
        })
    }

    async fn execute(&self, ctx: &ToolCtx, args: Value) -> Result<ToolOutcome, ToolError> {
        let path = path_arg(ctx, &args)?;
        let mut sheets = Vec::new();
        for sheet in args["sheets"].as_array().unwrap_or(&Vec::new()) {
            let name = sheet["name"].as_str().unwrap_or("Sheet").to_owned();
            let rows = sheet["rows"]
                .as_array()
                .map(|rows| rows.iter().map(string_array).collect::<Vec<_>>())
                .unwrap_or_default();
            sheets.push((name, rows));
        }
        if sheets.is_empty() {
            return Err(ToolError::InvalidArgs(
                "at least one sheet is required".into(),
            ));
        }
        create_xlsx(&path, &sheets).map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(ToolOutcome::text(format!("created {}", path.display())))
    }
}

pub struct OfficeCreatePptxTool;

#[async_trait]
impl Tool for OfficeCreatePptxTool {
    fn name(&self) -> &str {
        "office_create_pptx"
    }

    fn description(&self) -> &str {
        "Create a pptx presentation with a title and slides of bullets."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["path"],
            "additionalProperties": false,
            "properties": {
                "path": {"type": "string", "minLength": 1},
                "title": {"type": "string"},
                "slides": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "required": ["title"],
                        "additionalProperties": false,
                        "properties": {
                            "title": {"type": "string"},
                            "bullets": {"type": "array", "items": {"type": "string"}}
                        }
                    }
                }
            }
        })
    }

    async fn execute(&self, ctx: &ToolCtx, args: Value) -> Result<ToolOutcome, ToolError> {
        let path = path_arg(ctx, &args)?;
        let title = args["title"].as_str().unwrap_or("");
        let mut slides = Vec::new();
        for slide in args["slides"].as_array().unwrap_or(&Vec::new()) {
            slides.push((
                slide["title"].as_str().unwrap_or("").to_owned(),
                string_array(&slide["bullets"]),
            ));
        }
        create_pptx(&path, title, &slides).map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(ToolOutcome::text(format!("created {}", path.display())))
    }
}

fn string_array(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

pub fn register_tools(registry: &mut dshr_tools::ToolRegistry) {
    registry.register(crate::OfficeReadTool);
    registry.register(crate::OfficeCreateDocxTool);
    registry.register(crate::OfficeCreateXlsxTool);
    registry.register(crate::OfficeCreatePptxTool);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dshr_core::SessionId;
    use tokio_util::sync::CancellationToken;

    fn ctx(dir: &Path) -> ToolCtx {
        ToolCtx {
            cwd: dir.to_path_buf(),
            session_id: SessionId::new(),
            output_limit: 10_000,
            spill_dir: dir.join("spills"),
            cancel: CancellationToken::new(),
            prompt: None,
        }
    }

    fn write_zip(path: &Path, entries: &[(&str, &str)]) {
        let file = File::create(path).expect("zip file");
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, content) in entries {
            writer.start_file(*name, options).expect("zip entry");
            std::io::Write::write_all(&mut writer, content.as_bytes()).expect("zip write");
        }
        writer.finish().expect("zip finish");
    }

    #[test]
    fn extension_is_lowercased_and_empty_when_missing() {
        assert_eq!(extension(Path::new("Report.DOCX")), "docx");
        assert_eq!(extension(Path::new("a/b/c.XLSX")), "xlsx");
        assert_eq!(extension(Path::new("README")), "");
        assert_eq!(extension(Path::new("archive.tar.gz")), "gz");
    }

    #[test]
    fn creates_and_reads_docx() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.docx");
        create_docx(&path, "Title", &["Hello".into(), "World".into()]).expect("create");
        let text = read_docx(&path).expect("read");
        assert!(text.contains("Title"), "{text}");
        assert!(text.contains("Hello"), "{text}");
    }

    #[test]
    fn creates_and_reads_xlsx() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.xlsx");
        create_xlsx(
            &path,
            &[(
                "Data".into(),
                vec![
                    vec!["name".into(), "value".into()],
                    vec!["a".into(), "1".into()],
                ],
            )],
        )
        .expect("create");
        let text = read_xlsx(&path).expect("read");
        assert!(text.contains("Data"), "{text}");
        assert!(text.contains("value"), "{text}");
    }

    #[test]
    fn creates_and_reads_pptx() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.pptx");
        create_pptx(
            &path,
            "Deck",
            &[("First".into(), vec!["one".into(), "two".into()])],
        )
        .expect("create");
        let text = read_pptx(&path).expect("read");
        assert!(text.contains("Deck"), "{text}");
        assert!(text.contains("First"), "{text}");
    }

    #[test]
    fn read_text_dispatches_by_lowercase_extension() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("UPPER.DOCX");
        create_docx(&path, "Dispatched", &[]).expect("create");
        let text = read_text(&path).expect("read");
        assert!(text.contains("Dispatched"), "{text}");
    }

    #[test]
    fn read_text_rejects_unknown_formats() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notes.pdf");
        let error = read_text(&path).expect_err("pdf is unsupported");
        assert!(matches!(error, OfficeError::Unsupported(ref format) if format == "pdf"));
        assert_eq!(error.to_string(), "unsupported office format: pdf");

        let error = read_text(&dir.path().join("README")).expect_err("no extension");
        assert!(matches!(error, OfficeError::Unsupported(ref format) if format.is_empty()));
    }

    #[test]
    fn read_docx_reports_io_and_parse_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.docx");
        assert!(matches!(read_docx(&missing), Err(OfficeError::Io(_))));

        let garbage = dir.path().join("garbage.docx");
        std::fs::write(&garbage, b"this is not a zip").expect("write");
        assert!(matches!(read_docx(&garbage), Err(OfficeError::Parse(_))));

        let no_document = dir.path().join("no-document.docx");
        write_zip(&no_document, &[("word/other.xml", "<x/>")]);
        let error = read_docx(&no_document).expect_err("missing document part");
        assert!(
            matches!(error, OfficeError::Parse(ref message) if message.contains("word/document.xml")),
            "{error}"
        );
    }

    #[test]
    fn read_docx_concatenates_runs_and_trims_paragraphs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("runs.docx");
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hello </w:t></w:r><w:r><w:t>world</w:t></w:r></w:p><w:p><w:r><w:t>  padded  </w:t></w:r></w:p><w:p></w:p></w:body></w:document>"#;
        write_zip(&path, &[("word/document.xml", xml)]);
        assert_eq!(read_docx(&path).expect("read"), "Hello world\npadded\n\n");
    }

    #[test]
    fn read_docx_reports_malformed_xml() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("broken.docx");
        write_zip(
            &path,
            &[(
                "word/document.xml",
                "<w:document><w:body><w:p><w:t>oops</w:t></w:p></w:body></w:wrong>",
            )],
        );
        assert!(matches!(read_docx(&path), Err(OfficeError::Parse(_))));
    }

    #[test]
    fn read_xlsx_reports_parse_error_for_missing_or_invalid_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.xlsx");
        assert!(matches!(read_xlsx(&missing), Err(OfficeError::Parse(_))));

        let garbage = dir.path().join("garbage.xlsx");
        std::fs::write(&garbage, b"not a workbook").expect("write");
        assert!(matches!(read_xlsx(&garbage), Err(OfficeError::Parse(_))));
    }

    #[test]
    fn creates_xlsx_with_multiple_sheets_and_skips_blank_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("multi.xlsx");
        create_xlsx(
            &path,
            &[
                (
                    "First".into(),
                    vec![
                        vec!["a".into(), "b".into()],
                        vec![String::new(), String::new()],
                    ],
                ),
                ("Second".into(), vec![vec!["c".into()]]),
                ("Empty".into(), Vec::new()),
            ],
        )
        .expect("create");
        assert_eq!(
            read_xlsx(&path).expect("read"),
            "## First\na\tb\n## Second\nc\n## Empty\n"
        );
    }

    #[test]
    fn create_xlsx_maps_invalid_sheet_names_to_write_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("bad-name.xlsx");
        let name = "x".repeat(32);
        let error = create_xlsx(&path, &[(name, Vec::new())]).expect_err("name too long");
        assert!(matches!(error, OfficeError::Write(_)), "{error}");
    }

    #[test]
    fn create_docx_maps_io_errors_from_unwritable_parents() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("blocking-file");
        std::fs::write(&file, b"x").expect("write");
        let path = file.join("nested").join("a.docx");
        let error = create_docx(&path, "Title", &[]).expect_err("parent is a file");
        assert!(matches!(error, OfficeError::Io(_)), "{error}");
    }

    #[test]
    fn create_docx_creates_parent_directories_and_trims_paragraphs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("deep/y").join("nested.docx");
        create_docx(&path, "", &["  padded text  ".into()]).expect("create");
        assert_eq!(read_docx(&path).expect("read"), "padded text\n");
    }

    #[test]
    fn read_pptx_reports_io_and_parse_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.pptx");
        assert!(matches!(read_pptx(&missing), Err(OfficeError::Io(_))));

        let garbage = dir.path().join("garbage.pptx");
        std::fs::write(&garbage, b"not a zip").expect("write");
        assert!(matches!(read_pptx(&garbage), Err(OfficeError::Parse(_))));

        let broken_slide = dir.path().join("broken-slide.pptx");
        write_zip(
            &broken_slide,
            &[(
                "ppt/slides/slide1.xml",
                "<p:sld><a:p><a:t>oops</a:t></a:p></p:wrong>",
            )],
        );
        assert!(matches!(
            read_pptx(&broken_slide),
            Err(OfficeError::Parse(_))
        ));
    }

    #[test]
    fn read_pptx_orders_slides_numerically_and_ignores_other_parts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("ordered.pptx");
        write_zip(
            &path,
            &[
                (
                    "ppt/slides/slide10.xml",
                    "<p:sld><p:cSld><p:spTree><a:p><a:r><a:t>ten</a:t></a:r></a:p></p:spTree></p:cSld></p:sld>",
                ),
                (
                    "ppt/slides/slide2.xml",
                    "<p:sld><p:cSld><p:spTree><a:p><a:r><a:t>two</a:t></a:r></a:p></p:spTree></p:cSld></p:sld>",
                ),
                (
                    "ppt/slides/slide1.xml",
                    "<p:sld><p:cSld><p:spTree><a:p><a:r><a:t>one</a:t></a:r></a:p></p:spTree></p:cSld></p:sld>",
                ),
                (
                    "ppt/notesSlides/notesSlide1.xml",
                    "<p:notes><a:p><a:r><a:t>ignored note</a:t></a:r></a:p></p:notes>",
                ),
            ],
        );
        assert_eq!(
            read_pptx(&path).expect("read"),
            "## Slide 1\none\n## Slide 2\ntwo\n## Slide 10\nten\n"
        );
    }

    #[test]
    fn read_pptx_skips_empty_slide_paragraphs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("empty-paragraphs.pptx");
        write_zip(
            &path,
            &[(
                "ppt/slides/slide1.xml",
                "<p:sld><p:cSld><p:spTree><a:p></a:p><a:p><a:r><a:t>x</a:t></a:r></a:p><a:p><a:endParaRPr/></a:p></p:spTree></p:cSld></p:sld>",
            )],
        );
        assert_eq!(read_pptx(&path).expect("read"), "## Slide 1\nx\n");
    }

    #[test]
    fn slide_number_accepts_only_numbered_slide_parts() {
        assert_eq!(slide_number("ppt/slides/slide1.xml"), Some(1));
        assert_eq!(slide_number("ppt/slides/slide42.xml"), Some(42));
        assert_eq!(slide_number("ppt/slides/slide.xml"), None);
        assert_eq!(slide_number("ppt/slides/slide1.xml.bak"), None);
        assert_eq!(slide_number("ppt/slideLayouts/slideLayout1.xml"), None);
        assert_eq!(slide_number("slides/slide1.xml"), None);
    }

    #[test]
    fn create_pptx_without_content_writes_one_blank_slide() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("blank.pptx");
        create_pptx(&path, "", &[]).expect("create");
        assert_eq!(read_pptx(&path).expect("read"), "## Slide 1\n");
    }

    #[test]
    fn create_pptx_writes_multiple_slides_in_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("deck.pptx");
        create_pptx(
            &path,
            "Deck",
            &[
                ("First".into(), vec!["one".into(), "two".into()]),
                ("Second".into(), vec!["three".into()]),
            ],
        )
        .expect("create");
        assert_eq!(
            read_pptx(&path).expect("read"),
            "## Slide 1\nDeck\n## Slide 2\nFirst\none\ntwo\n## Slide 3\nSecond\nthree\n"
        );
    }

    #[tokio::test]
    async fn read_tool_requires_a_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = OfficeReadTool
            .execute(&ctx(dir.path()), json!({}))
            .await
            .expect_err("missing path");
        assert!(matches!(error, ToolError::InvalidArgs(ref m) if m == "path is required"));
    }

    #[tokio::test]
    async fn read_tool_returns_placeholder_for_empty_documents() {
        let dir = tempfile::tempdir().expect("tempdir");
        create_docx(&dir.path().join("empty.docx"), "", &[]).expect("create");
        let outcome = OfficeReadTool
            .execute(&ctx(dir.path()), json!({"path": "empty.docx"}))
            .await
            .expect("read");
        assert_eq!(outcome.content, "(empty document)");
    }

    #[tokio::test]
    async fn read_tool_maps_unsupported_formats_to_failed() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("notes.txt"), b"hello").expect("write");
        let error = OfficeReadTool
            .execute(&ctx(dir.path()), json!({"path": "notes.txt"}))
            .await
            .expect_err("unsupported");
        assert!(
            matches!(error, ToolError::Failed(ref message) if message == "unsupported office format: txt"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn create_xlsx_tool_requires_at_least_one_sheet() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = OfficeCreateXlsxTool
            .execute(
                &ctx(dir.path()),
                json!({"path": "empty.xlsx", "sheets": []}),
            )
            .await
            .expect_err("no sheets");
        assert!(
            matches!(error, ToolError::InvalidArgs(ref m) if m == "at least one sheet is required")
        );
    }

    #[tokio::test]
    async fn create_tools_require_a_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let context = ctx(dir.path());

        for error in [
            OfficeCreateDocxTool
                .execute(&context, json!({}))
                .await
                .expect_err("docx"),
            OfficeCreateXlsxTool
                .execute(&context, json!({"sheets": []}))
                .await
                .expect_err("xlsx"),
            OfficeCreatePptxTool
                .execute(&context, json!({}))
                .await
                .expect_err("pptx"),
        ] {
            assert!(matches!(error, ToolError::InvalidArgs(ref m) if m == "path is required"));
        }
    }

    #[tokio::test]
    async fn create_xlsx_tool_writes_workbook() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outcome = OfficeCreateXlsxTool
            .execute(
                &ctx(dir.path()),
                json!({
                    "path": "out.xlsx",
                    "sheets": [{"name": "Data", "rows": [["x", "y"]]}]
                }),
            )
            .await
            .expect("create");
        let path = dir.path().join("out.xlsx");
        assert_eq!(outcome.content, format!("created {}", path.display()));
        assert!(path.is_file());
        assert_eq!(read_xlsx(&path).expect("read"), "## Data\nx\ty\n");
    }

    #[tokio::test]
    async fn create_docx_tool_writes_document() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outcome = OfficeCreateDocxTool
            .execute(
                &ctx(dir.path()),
                json!({
                    "path": "out.docx",
                    "title": "Title",
                    "paragraphs": ["Body"]
                }),
            )
            .await
            .expect("create");
        assert_eq!(
            outcome.content,
            format!("created {}", dir.path().join("out.docx").display())
        );
        assert_eq!(
            read_docx(&dir.path().join("out.docx")).expect("read"),
            "Title\nBody\n"
        );
    }

    #[tokio::test]
    async fn create_pptx_tool_writes_presentation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outcome = OfficeCreatePptxTool
            .execute(
                &ctx(dir.path()),
                json!({
                    "path": "deck.pptx",
                    "title": "Deck",
                    "slides": [{"title": "First", "bullets": ["one"]}]
                }),
            )
            .await
            .expect("create");
        assert!(
            outcome.content.ends_with("deck.pptx"),
            "{}",
            outcome.content
        );
        assert_eq!(
            read_pptx(&dir.path().join("deck.pptx")).expect("read"),
            "## Slide 1\nDeck\n## Slide 2\nFirst\none\n"
        );
    }

    #[test]
    fn registers_all_office_tools() {
        let mut registry = dshr_tools::ToolRegistry::new();
        register_tools(&mut registry);
        assert_eq!(
            registry.names(),
            vec![
                "office_create_docx",
                "office_create_pptx",
                "office_create_xlsx",
                "office_read",
            ]
        );
    }
}
