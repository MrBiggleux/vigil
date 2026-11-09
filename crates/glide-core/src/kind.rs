//! What a file *is*, in words people use, plus a colour family for its icon.

/// Broad families, each with its own icon and colour in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Folder,
    Image,
    Vector,
    Video,
    Audio,
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Archive,
    Code,
    Text,
    Executable,
    Font,
    Other,
}

impl Kind {
    /// Stable identifier used by the UI to pick an icon colour.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Image => "image",
            Kind::Vector => "vector",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Pdf => "pdf",
            Kind::Document => "document",
            Kind::Spreadsheet => "spreadsheet",
            Kind::Presentation => "presentation",
            Kind::Archive => "archive",
            Kind::Code => "code",
            Kind::Text => "text",
            Kind::Executable => "app",
            Kind::Font => "font",
            Kind::Other => "other",
        }
    }

    pub fn has_thumbnail(self) -> bool {
        matches!(self, Kind::Image | Kind::Vector)
    }

    pub fn is_textual(self) -> bool {
        matches!(self, Kind::Code | Kind::Text)
    }
}

/// Classifies by extension (lower-case, without the dot).
pub fn classify(ext: &str) -> Kind {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tif" | "tiff" | "heic"
        | "avif" | "raw" | "cr2" | "nef" => Kind::Image,
        "svg" => Kind::Vector,
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "flv" => Kind::Video,
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => Kind::Audio,
        "pdf" => Kind::Pdf,
        "doc" | "docx" | "odt" | "rtf" | "pages" => Kind::Document,
        "xls" | "xlsx" | "xlsm" | "ods" | "csv" | "numbers" => Kind::Spreadsheet,
        "ppt" | "pptx" | "odp" | "key" => Kind::Presentation,
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "cab" | "iso"
        | "nupkg" => Kind::Archive,
        "rs" | "cs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "java" | "kt" | "go"
        | "c" | "h" | "cpp" | "hpp" | "cc" | "rb" | "php" | "swift" | "html" | "htm" | "css"
        | "scss" | "less" | "sql" | "sh" | "ps1" | "psm1" | "bat" | "cmd" | "json" | "xml"
        | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "csproj" | "sln" | "props"
        | "targets" | "config" | "razor" | "cshtml" | "vue" | "svelte" | "slint" | "lua"
        | "dart" | "gradle" | "lock" | "editorconfig" | "gitignore" | "dockerfile" => Kind::Code,
        "txt" | "md" | "markdown" | "log" | "rst" | "nfo" | "env" => Kind::Text,
        "exe" | "msi" | "msix" | "appx" | "app" | "dmg" | "deb" | "rpm" | "appimage" | "lnk"
        | "url" => Kind::Executable,
        "ttf" | "otf" | "woff" | "woff2" => Kind::Font,
        _ => Kind::Other,
    }
}

/// Human description, e.g. "PNG image", "Word document", "Folder".
pub fn describe(kind: Kind, ext: &str) -> String {
    let upper = ext.to_uppercase();
    let specific = match ext {
        "docx" | "doc" => Some("Word document"),
        "xlsx" | "xls" | "xlsm" => Some("Excel workbook"),
        "pptx" | "ppt" => Some("PowerPoint presentation"),
        "csv" => Some("CSV table"),
        "md" | "markdown" => Some("Markdown document"),
        "txt" => Some("Text file"),
        "log" => Some("Log file"),
        "exe" => Some("Application"),
        "msi" => Some("Windows installer"),
        "lnk" => Some("Shortcut"),
        "url" => Some("Internet shortcut"),
        "json" => Some("JSON file"),
        "cs" => Some("C# source"),
        "rs" => Some("Rust source"),
        "ts" | "tsx" => Some("TypeScript source"),
        "js" | "jsx" | "mjs" | "cjs" => Some("JavaScript source"),
        "py" => Some("Python script"),
        "html" | "htm" => Some("Web page"),
        "sln" => Some("Visual Studio solution"),
        "csproj" => Some("C# project"),
        "iso" => Some("Disc image"),
        _ => None,
    };
    if let Some(s) = specific {
        return s.into();
    }
    let family = match kind {
        Kind::Folder => return "Folder".into(),
        Kind::Image => "image",
        Kind::Vector => "vector image",
        Kind::Video => "video",
        Kind::Audio => "audio",
        Kind::Pdf => return "PDF document".into(),
        Kind::Document => "document",
        Kind::Spreadsheet => "spreadsheet",
        Kind::Presentation => "presentation",
        Kind::Archive => "archive",
        Kind::Code => "source file",
        Kind::Text => "text file",
        Kind::Executable => "program",
        Kind::Font => "font",
        Kind::Other if ext.is_empty() => return "File".into(),
        Kind::Other => "file",
    };
    if upper.is_empty() {
        family[..1].to_uppercase() + &family[1..]
    } else {
        format!("{upper} {family}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_and_describes() {
        assert_eq!(classify("png"), Kind::Image);
        assert_eq!(classify("svg"), Kind::Vector);
        assert_eq!(describe(Kind::Image, "png"), "PNG image");
        assert_eq!(describe(classify("docx"), "docx"), "Word document");
        assert_eq!(describe(Kind::Other, ""), "File");
        assert_eq!(describe(Kind::Other, "xyz"), "XYZ file");
    }
}
