//! What kind of file it is, read from the file itself (ADR 0214).
//!
//! A name can say anything, so the first bytes decide. The name only tells
//! apart kinds that begin alike, such as an old Word and an old Excel file.

pub const UNKNOWN: &str = "application/octet-stream";
pub const PDF: &str = "application/pdf";
pub const DWG: &str = "image/vnd.dwg";

/// How much of a file's start [`detect`] wants.
pub const HEAD: u64 = 4096;
/// And of its end. A zip lists what it holds there.
pub const TAIL: u64 = 64 * 1024;

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

/// The media type of a file, from its first [`HEAD`] bytes, its last
/// [`TAIL`] and its name.
pub fn detect(name: &str, head: &[u8], tail: &[u8]) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext.trim().to_ascii_lowercase()).unwrap_or_default();
    let holds = |all: &[u8], what: &[u8]| all.windows(what.len()).any(|w| w == what);
    let after = |at: usize| head.get(at..).unwrap_or_default();
    // A PDF may have a little before its mark.
    if holds(&head[..head.len().min(1024)], b"%PDF-") {
        return PDF;
    }
    match head {
        [0x89, b'P', b'N', b'G', ..] => return "image/png",
        [0xFF, 0xD8, 0xFF, ..] => return "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => return "image/gif",
        [b'I', b'I', b'*', 0, ..] | [b'M', b'M', 0, b'*', ..] => return "image/tiff",
        [b'R', b'I', b'F', b'F', ..] if after(8).starts_with(b"WEBP") => return "image/webp",
        // `AC1032` and the like: the version of the drawing.
        [b'A', b'C', b'1', b'0', a, b, ..] if a.is_ascii_digit() && b.is_ascii_digit() => return DWG,
        [b'M', b'Z', ..] => return "application/vnd.microsoft.portable-executable",
        _ => {}
    }
    if after(4).starts_with(b"ftyp") {
        return match after(8).get(..4).unwrap_or_default() {
            b"heic" | b"heix" | b"heim" | b"heis" | b"mif1" | b"msf1" => "image/heic",
            b"avif" => "image/avif",
            b"qt  " => "video/quicktime",
            _ => "video/mp4",
        };
    }
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        let has = |what: &[u8]| holds(tail, what);
        return if has(b"word/document") {
            DOCX
        } else if has(b"xl/workbook") {
            XLSX
        } else if has(b"ppt/presentation") {
            PPTX
        } else {
            "application/zip"
        };
    }
    // Microsoft's older container: Word, Excel, Outlook and Revit share it.
    if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return match ext.as_str() {
            "doc" | "dot" => "application/msword",
            "xls" | "xlt" => "application/vnd.ms-excel",
            "ppt" => "application/vnd.ms-powerpoint",
            "msg" => "application/vnd.ms-outlook",
            "rvt" | "rfa" | "rte" | "rft" => "application/vnd.autodesk.revit",
            _ => UNKNOWN,
        };
    }
    let utf16: Vec<u8> = "SketchUp".encode_utf16().flat_map(u16::to_le_bytes).collect();
    if holds(&head[..head.len().min(64)], &utf16) {
        return "application/vnd.sketchup.skp";
    }
    if head.starts_with(b"AutoCAD Binary DXF") {
        return "image/vnd.dxf";
    }
    text(&ext, head).unwrap_or(UNKNOWN)
}

fn text(ext: &str, head: &[u8]) -> Option<&'static str> {
    // The last character may be cut in two.
    let words = match std::str::from_utf8(head) {
        Ok(all) => all,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&head[..e.valid_up_to()]).ok()?,
        // Older programs write one byte a letter. Only the name can tell.
        Err(_) if !head.contains(&0) => return matches!(ext, "txt" | "csv" | "dxf" | "eml").then(|| by_name(ext)),
        Err(_) => return None,
    };
    if words.is_empty() || words.contains('\0') {
        return None;
    }
    let mut lines = words.trim_start_matches('\u{feff}').lines().map(str::trim);
    let first = lines.next().unwrap_or_default();
    if first == "ISO-10303-21;" {
        return Some("application/x-step");
    }
    // A group code, then its value. 999 is a remark.
    if (first == "0" && lines.next() == Some("SECTION")) || (first == "999" && ext == "dxf") {
        return Some("image/vnd.dxf");
    }
    Some(by_name(ext))
}

fn by_name(ext: &str) -> &'static str {
    match ext {
        "csv" => "text/csv",
        "dxf" => "image/vnd.dxf",
        "eml" => "message/rfc822",
        _ => "text/plain",
    }
}

/// What a person calls a file of this type.
pub fn says(media: &str) -> &'static str {
    match media {
        PDF => "PDF",
        DWG => "DWG drawing",
        "image/vnd.dxf" => "DXF drawing",
        DOCX | "application/msword" => "Word",
        XLSX | "application/vnd.ms-excel" => "Excel",
        PPTX | "application/vnd.ms-powerpoint" => "PowerPoint",
        "application/vnd.autodesk.revit" => "Revit",
        "application/vnd.sketchup.skp" => "SketchUp",
        "application/x-step" => "IFC or STEP model",
        "message/rfc822" | "application/vnd.ms-outlook" => "Email",
        "application/zip" => "Zip",
        "application/vnd.microsoft.portable-executable" => "Program",
        "text/csv" => "CSV",
        m if m.starts_with("image/") => "Picture",
        m if m.starts_with("video/") => "Video",
        m if m.starts_with("text/") => "Text",
        _ => "File",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_says_what_it_is_and_the_name_does_not() {
        let is = |name: &str, bytes: &[u8]| says(detect(name, bytes, bytes));
        assert_eq!(is("plan.dwg", b"%PDF-1.7 ..."), "PDF");
        assert_eq!(is("plan.pdf", b"AC1032\0\0"), "DWG drawing");
        assert_eq!(is("plan.pdf", b"MZ\x90\0"), "Program");
        assert_eq!(is("plan.pdf", b"\0\x01\x02nothing known"), "File");
        assert_eq!(is("a", b"  0\r\nSECTION\r\n  2\r\nHEADER"), "DXF drawing");
        assert_eq!(is("model.ifc", b"ISO-10303-21;\nHEADER;"), "IFC or STEP model");
        assert_eq!(is("loads.csv", b"a,b\n1,2"), "CSV");
        assert_eq!(is("notes", "plain words, 12\u{2032}".as_bytes()), "Text");
        assert_eq!(is("img.dat", b"\0\0\0\x18ftypheic\0\0"), "Picture");
        assert_eq!(is("empty", b""), "File");
    }

    #[test]
    fn office_files_are_told_apart() {
        let zip = |inside: &[u8]| [b"PK\x03\x04[Content_Types].xml", inside].concat();
        let is = |name: &str, bytes: &[u8]| says(detect(name, bytes, bytes));
        assert_eq!(is("a.zip", &zip(b"word/document.xml")), "Word");
        assert_eq!(is("a.docx", &zip(b"xl/workbook.xml")), "Excel");
        assert_eq!(is("a.docx", &zip(b"photo.jpg")), "Zip");
        let old = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        assert_eq!(is("letter.msg", &old), "Email");
        assert_eq!(is("house.RVT", &old), "Revit");
        assert_eq!(is("what.pdf", &old), "File");
    }

    #[test]
    fn a_letter_cut_in_two_at_the_end_is_still_text() {
        let cut = &"12\u{2032}".as_bytes()[..4];
        assert_eq!(detect("n.txt", cut, cut), "text/plain");
    }
}
