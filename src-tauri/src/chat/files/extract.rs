//! Bounded, local parsing. Never expose parser diagnostics or uploaded bytes
//! in errors, and never pass a user-supplied path to a filesystem API.
use super::Source;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use image::{DynamicImage, ImageDecoder, ImageFormat, Limits};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::time::{Duration, Instant};

pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
const DIRECT: usize = 16 * 1024;
const CHUNK: usize = 3072;
const MAX_PAGES: usize = 250;
const PDF_LIMIT: usize = 4 * 1024 * 1024;
const INVALID: &str = "Could not read this file. Try replacing it.";
const PDF_ERROR: &str = "Could not extract PDF text. Try an unlocked, text-based PDF.";
const IMAGE_ERROR: &str = "Invalid or oversized image. Choose a smaller PNG or JPEG.";
const UNSUPPORTED: &str =
    "Unsupported format. Choose PNG, JPEG, PDF, text, Markdown or source code.";

pub(super) fn display_name(name: &str) -> String {
    let label = name.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let name: String = label
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(255)
        .collect();
    if name.is_empty() {
        "Untitled".into()
    } else {
        name
    }
}

pub(super) fn classify(name: &str, size: usize) -> (&'static str, &'static str) {
    let extension = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let mime = match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "pdf" => "application/pdf",
        "md" | "markdown" | "mdx" => "text/markdown",
        "" | "txt" | "text" | "log" | "csv" | "tsv" | "json" | "jsonl" | "jsonc" | "xml"
        | "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "properties" | "html" | "htm"
        | "css" | "less" | "scss" | "sass" | "vue" | "svelte" | "astro" | "js" | "jsx" | "cjs"
        | "mjs" | "ts" | "tsx" | "mts" | "cts" | "rs" | "py" | "rb" | "go" | "c" | "h" | "cc"
        | "hh" | "cpp" | "cxx" | "hpp" | "cs" | "java" | "scala" | "kt" | "kts" | "swift" | "m"
        | "mm" | "php" | "sh" | "ps1" | "bash" | "zsh" | "fish" | "sql" | "lua" | "pl" | "r"
        | "dart" | "ex" | "exs" | "erl" | "hs" | "fs" | "zig" | "graphql" | "proto" | "diff"
        | "patch" | "tex" | "rst" => "text/plain",
        _ => "application/octet-stream",
    };
    let search = mime == "application/pdf" || (mime.starts_with("text/") && size > DIRECT);
    (mime, if search { "search" } else { "direct" })
}

pub(super) struct Document {
    pub bytes: Vec<u8>,
    pub passages: Vec<(String, String)>,
}

pub(super) fn process(source: &mut Source, data: String) -> Result<Document, &'static str> {
    if source.size > MAX_BYTES || data.len() > MAX_BYTES.div_ceil(3) * 4 {
        return Err("File exceeds the 8 MiB limit. Choose a smaller file.");
    }
    let mut bytes = STANDARD.decode(data).map_err(|_| INVALID)?;
    if bytes.len() != source.size || bytes.is_empty() {
        return Err(INVALID);
    }
    source.hash = format!("{:x}", Sha256::digest(&bytes));
    // Clipboard files can arrive without an extension. Detect only known
    // binary signatures and still require a successful full decode.
    if !source.name.contains('.') {
        let inferred = if bytes.starts_with(b"%PDF-") {
            Some(("application/pdf", "search"))
        } else {
            match image::guess_format(&bytes) {
                Ok(ImageFormat::Png) => Some(("image/png", "direct")),
                Ok(ImageFormat::Jpeg) => Some(("image/jpeg", "direct")),
                _ => None,
            }
        };
        if let Some((mime, mode)) = inferred {
            source.mime = mime.into();
            source.mode = mode.into();
        }
    }
    let mut passages = Vec::new();
    match source.mime.as_str() {
        "application/pdf" => pdf(&bytes, &mut passages)?,
        "image/png" | "image/jpeg" => bytes = image(&bytes, source.mime == "image/png")?,
        "text/markdown" | "text/plain" => {
            let problem = "Expected readable UTF-8 text. Convert the file to UTF-8 first.";
            let text = std::str::from_utf8(&bytes).map_err(|_| problem)?;
            if text.trim().is_empty() || text.chars().any(|c| c.is_control() && !c.is_whitespace())
            {
                return Err(problem);
            }
            if source.mode == "search" {
                split(text, None, &mut passages);
            }
        }
        _ => return Err(UNSUPPORTED),
    }
    Ok(Document { bytes, passages })
}

fn pdf(bytes: &[u8], passages: &mut Vec<(String, String)>) -> Result<(), &'static str> {
    let started = Instant::now();
    if !bytes.starts_with(b"%PDF-") {
        return Err(PDF_ERROR);
    }
    let doc = lopdf::Document::load_mem_with_options(
        bytes,
        lopdf::LoadOptions {
            strict: true,
            ..lopdf::LoadOptions::with_max_decompressed_size(PDF_LIMIT)
        },
    )
    .map_err(|_| PDF_ERROR)?;
    if doc.is_encrypted() {
        return Err(PDF_ERROR);
    }
    if doc.objects.len() > 32_768 {
        return Err("This PDF is too complex. Split it into smaller documents.");
    }
    let pages = doc.page_iter().take(MAX_PAGES + 1).count();
    if pages > MAX_PAGES {
        return Err("PDF exceeds 250 pages. Split it into smaller documents.");
    }
    let mut total = 0;
    for page in 1..=pages {
        if started.elapsed() > Duration::from_secs(30) {
            return Err("PDF extraction timed out. Split it into smaller documents.");
        }
        let text = doc
            .extract_text_with_limit(&[page as u32], PDF_LIMIT)
            .map_err(|_| PDF_ERROR)?;
        total += text.len();
        if total > MAX_BYTES {
            return Err("PDF text exceeds 8 MiB. Split it into smaller documents.");
        }
        split(text.trim(), Some(page), passages);
    }
    if passages.is_empty() {
        return Err("No readable PDF text. Scanned pages need OCR before import.");
    }
    Ok(())
}

fn image(bytes: &[u8], png: bool) -> Result<Vec<u8>, &'static str> {
    const DECODED: u64 = 48 * 1024 * 1024;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    limits.max_alloc = Some(DECODED);
    let mut decoder: Box<dyn ImageDecoder + '_> = if png {
        let decoder =
            image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits.clone())
                .map_err(|_| IMAGE_ERROR)?;
        if decoder.is_apng().map_err(|_| IMAGE_ERROR)? {
            return Err("Animated images are unsupported. Choose a still image.");
        }
        Box::new(decoder)
    } else {
        Box::new(
            image::codecs::jpeg::JpegDecoder::new(Cursor::new(bytes)).map_err(|_| IMAGE_ERROR)?,
        )
    };
    decoder.set_limits(limits).map_err(|_| IMAGE_ERROR)?;
    if decoder.total_bytes() > DECODED {
        return Err(IMAGE_ERROR);
    }

    // Transfer only the visible image, never EXIF location, hidden comments,
    // appended bytes or a source path. Bake orientation into the pixels.
    let orientation = decoder.orientation().map_err(|_| IMAGE_ERROR)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| IMAGE_ERROR)?;
    image.apply_orientation(orientation);
    let mut output = Cursor::new(Vec::new());
    let format = if png {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    image
        .write_to(&mut output, format)
        .map_err(|_| IMAGE_ERROR)?;
    let bytes = output.into_inner();
    if bytes.len() > MAX_BYTES {
        return Err(IMAGE_ERROR);
    }
    Ok(bytes)
}

pub(super) fn lines(first: usize, text: &str) -> String {
    match text.lines().count() {
        0 | 1 => format!("Line {first}"),
        count => format!("Lines {first}–{}", first + count - 1),
    }
}

// Keep contiguous source bytes and prefer whole lines or words. An unusually
// long line can span several chunks, each with its own stable location.
fn split(mut text: &str, page: Option<usize>, passages: &mut Vec<(String, String)>) {
    let mut first = 1;
    let mut part = 1;
    while !text.is_empty() {
        let mut n = text.floor_char_boundary(CHUNK);
        if n < text.len() {
            let window = &text[..n];
            if let Some(at) = window.rfind('\n') {
                n = at + 1;
            } else if let Some(at) = window.rfind(' ') {
                n = at + 1;
            }
        }
        let (chunk, rest) = text.split_at(n);
        let mut location = match page {
            Some(p) => format!("Page {p}"),
            None => lines(first, chunk),
        };
        if (part > 1 || !rest.is_empty()) && (page.is_some() || chunk.lines().count() == 1) {
            location.push_str(&format!(" · part {part}"));
        }
        passages.push((location, chunk.to_owned()));
        first += chunk.bytes().filter(|&b| b == b'\n').count();
        text = rest;
        part += 1;
    }
}
