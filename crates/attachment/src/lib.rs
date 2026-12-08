#![forbid(unsafe_code)]
//! Attachment classification shared by the HTTP server and the Web UI.
//!
//! The table used to be copied: the server decided which files to inline as
//! text, the composer decided which files to accept, and the two lists could
//! drift apart silently. One source now answers both, and each runtime adds
//! only the nuance it owns.

/// Image types the agent accepts as vision blocks.
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/// Media types that are always text, whatever the file name says.
const TEXT_TYPES: [&str; 7] = [
    "application/json",
    "application/xml",
    "application/yaml",
    "application/x-yaml",
    "application/toml",
    "application/csv",
    "application/x-ndjson",
];

/// File extensions that make an untyped (or octet-stream) file text.
const TEXT_EXTENSIONS: [&str; 31] = [
    "txt", "text", "md", "markdown", "log", "json", "jsonl", "csv", "tsv", "xml", "yaml", "yml",
    "toml", "ini", "cfg", "conf", "rs", "py", "js", "ts", "tsx", "jsx", "go", "java", "rb", "sh",
    "zsh", "sql", "html", "css", "tex",
];

/// Lower-cased extension of `name`, or `""` when it has none.
fn extension(name: &str) -> String {
    name.rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Whether the bytes are an image the model can see.
#[must_use]
pub fn is_image(media_type: &str) -> bool {
    IMAGE_TYPES.contains(&media_type)
}

/// Whether the bytes are a PDF the server extracts text from.
#[must_use]
pub fn is_pdf(media_type: &str) -> bool {
    media_type == "application/pdf"
}

/// Whether the attachment is inlined as text (server side).
#[must_use]
pub fn is_text(media_type: &str, name: &str) -> bool {
    if media_type.starts_with("text/") || TEXT_TYPES.contains(&media_type) {
        return true;
    }
    let extension = extension(name);
    (media_type.is_empty() || media_type == "application/octet-stream")
        && TEXT_EXTENSIONS.contains(&extension.as_str())
}

/// Whether the composer should accept the file at all.
#[must_use]
pub fn accepted(media_type: &str, name: &str) -> bool {
    is_image(media_type) || is_pdf(media_type) || is_text(media_type, name)
        // A `.pdf` that arrived without a media type is still a PDF to the user.
        || extension(name) == "pdf"
}

/// Chip label for the attachment: `IMG`, `PDF` or `TXT`.
#[must_use]
pub fn kind_label(media_type: &str, name: &str) -> &'static str {
    if is_pdf(media_type) || extension(name) == "pdf" {
        "PDF"
    } else if media_type.starts_with("image/") {
        "IMG"
    } else {
        "TXT"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_pdfs_and_text_files_are_accepted() {
        assert!(accepted("image/png", "pixel.png"));
        assert!(accepted("image/webp", "shot.webp"));
        assert!(accepted("application/pdf", "brief.pdf"));
        assert!(accepted("text/plain", "notes.txt"));
        assert!(accepted("text/markdown", "README.md"));
        // Browsers sometimes report an empty or octet-stream type for code
        // files; the extension decides.
        assert!(accepted("", "main.rs"));
        assert!(accepted("application/octet-stream", "notes.md"));
        // A PDF without a media type is still a PDF for the user.
        assert!(accepted("", "brief.pdf"));
    }

    #[test]
    fn binaries_and_unknown_extensions_are_refused() {
        assert!(!accepted("application/x-msdownload", "setup.exe"));
        assert!(!accepted("application/octet-stream", "archive.zip"));
        assert!(!accepted("", "binary"));
        assert!(!accepted("video/mp4", "clip.mp4"));
    }

    #[test]
    fn text_classification_ignores_the_name_when_the_type_is_known() {
        assert!(is_text("application/json", "data.bin"));
        assert!(is_text("text/x-markdown", "x"));
        assert!(is_text("", "paper.tex"));
        assert!(!is_text("application/pdf", "brief.pdf"));
        // A PDF must never be inlined as text; the server extracts it instead.
        assert!(!is_text("", "brief.pdf"));
        assert!(is_text("", "notes.txt"));
        assert!(is_text("application/octet-stream", "main.py"));
    }

    #[test]
    fn chips_label_the_file_kind() {
        assert_eq!(kind_label("application/pdf", "a.pdf"), "PDF");
        assert_eq!(kind_label("", "a.pdf"), "PDF");
        assert_eq!(kind_label("text/plain", "a.txt"), "TXT");
        assert_eq!(kind_label("image/jpeg", "a.jpg"), "IMG");
        assert_eq!(kind_label("image/avif", "a.avif"), "IMG");
    }
}
