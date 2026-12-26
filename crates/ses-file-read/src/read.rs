//! One file, read in this process.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageReader};
use minicbor::{Decode, Encode};
use ses_ports::SesResult;
use ses_ports::readings::{Bytes, FileReader, PageWords, Reading};
use unicode_normalization::UnicodeNormalization;

use crate::office;

/// Goes up when files should be read again.
pub const VERSION: u32 = 1;
/// The longer side of the small picture, pixels.
const SIDE: u32 = 320;
/// The most words kept of one file, bytes.
const MOST_WORDS: usize = 32 << 20;

/// A part of a reading, in the order it is found.
#[derive(Debug, Encode, Decode)]
pub(crate) enum Part {
    #[n(0)]
    Pages(#[n(0)] u32),
    #[n(1)]
    Pixels(#[n(0)] [u32; 2]),
    #[n(2)]
    Picture(
        #[n(0)]
        #[cbor(with = "minicbor::bytes")]
        Vec<u8>,
    ),
    #[n(3)]
    Words(#[n(0)] PageWords),
    #[n(4)]
    Problem(#[n(0)] String),
    #[n(5)]
    Done,
}

#[derive(Clone, Copy)]
enum Kind {
    Pdf,
    Photo,
    Word,
    Slides,
    Workbook,
    Text,
}

fn kind(media: &str) -> Option<Kind> {
    Some(match media {
        "application/pdf" => Kind::Pdf,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif" | "image/tiff" => Kind::Photo,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => Kind::Word,
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => Kind::Slides,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" | "application/vnd.ms-excel" => Kind::Workbook,
        "text/plain" | "text/csv" => Kind::Text,
        _ => return None,
    })
}

/// Whether files of this type can be read.
pub fn reads(media: &str) -> bool {
    kind(media).is_some()
}

/// Puts a reading together from its parts.
#[derive(Default)]
pub(crate) struct Sum {
    pub(crate) reading: Reading,
    pub(crate) picture: Vec<u8>,
    pub(crate) done: bool,
}

impl Sum {
    pub(crate) fn add(&mut self, part: Part) {
        match part {
            Part::Pages(n) => self.reading.pages = n,
            Part::Pixels(size) => self.reading.pixels = Some(size),
            Part::Picture(picture) => self.picture = picture,
            Part::Words(words) => self.reading.words.push(words),
            Part::Problem(why) => self.reading.problem = why,
            Part::Done => self.done = true,
        }
    }
}

/// Read a file, telling each part as soon as it is known.
pub(crate) fn read(media: &str, bytes: &[u8], tell: &mut dyn FnMut(Part)) {
    let mut left = MOST_WORDS;
    let mut words = |tell: &mut dyn FnMut(Part), name: String, text: &str| {
        // One form for letters that have several: `ﬁ` is `fi`, `½` is `1⁄2`.
        let mut words: String = text.nfkc().filter(|c| *c != '\u{ad}').collect();
        let cut = words.floor_char_boundary(left);
        words.truncate(cut);
        left -= words.len();
        tell(Part::Words(PageWords { name, words }));
    };
    let outcome = match kind(media) {
        None => Err("SES cannot read this type of file.".to_string()),
        Some(Kind::Pdf) => (|| {
            let pages = ses_plan_read::tiles::page_sizes(bytes)?.len() as u32;
            tell(Part::Pages(pages));
            tell(Part::Picture(ses_plan_read::tiles::small(bytes, 1, SIDE)?));
            ses_plan_read::words::each_page(bytes, |text| words(tell, String::new(), &text))
        })(),
        Some(Kind::Photo) => photo(bytes, tell),
        Some(Kind::Word) => office::document(bytes).map(|text| words(tell, String::new(), &text)),
        Some(Kind::Slides) => office::slides(bytes, |text| words(tell, String::new(), &text)),
        Some(Kind::Workbook) => office::workbook(bytes, |sheet, text| words(tell, sheet, &text)),
        Some(Kind::Text) => {
            words(tell, String::new(), &plain(bytes));
            Ok(())
        }
    };
    if let Err(why) = outcome {
        tell(Part::Problem(why));
    }
    tell(Part::Done);
}

fn photo(bytes: &[u8], tell: &mut dyn FnMut(Part)) -> Result<(), String> {
    let why = |e: image::ImageError| format!("The picture could not be read: {e}");
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(why)?;
    // A phone writes down how it was held instead of turning the picture.
    let turned = decoder.orientation().map_err(why)?;
    let mut photo = DynamicImage::from_decoder(decoder).map_err(why)?;
    photo.apply_orientation(turned);
    tell(Part::Pixels([photo.width(), photo.height()]));
    let small = if photo.width().max(photo.height()) > SIDE { photo.thumbnail(SIDE, SIDE) } else { photo };
    let mut out = Cursor::new(Vec::new());
    if small.color().has_alpha() {
        small.to_rgba8().write_to(&mut out, image::ImageFormat::Png).map_err(why)?;
    } else {
        small.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).map_err(why)?;
    }
    tell(Part::Picture(out.into_inner()));
    Ok(())
}

/// Text in UTF-8 or UTF-16, or one byte a letter as older programs wrote it.
fn plain(bytes: &[u8]) -> String {
    let wide = |pair: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|b| pair([b[0], b[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_string(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

/// Reads in the caller's process: for tests, never for files from outside.
pub struct InPlace;

impl FileReader for InPlace {
    fn version(&self) -> u32 {
        VERSION
    }

    fn reads(&self, media: &str) -> bool {
        reads(media)
    }

    fn read(&self, media: &str, size: u64, bytes: &mut Bytes<'_>) -> SesResult<(Reading, Vec<u8>)> {
        let mut sum = Sum::default();
        read(media, &bytes(0, size)?, &mut |part| sum.add(part));
        Ok((sum.reading, sum.picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(media: &str, bytes: &[u8]) -> Sum {
        let mut sum = Sum::default();
        read(media, bytes, &mut |part| sum.add(part));
        assert!(sum.done);
        sum
    }

    #[test]
    fn a_pdf_has_pages_a_picture_and_words() {
        let sum = all("application/pdf", &ses_plan_read::sample::cad_plan_pdf());
        assert_eq!(sum.reading.pages, 1);
        assert_eq!(sum.reading.words.len(), 1);
        assert!(!sum.reading.words[0].words.trim().is_empty());
        let picture = image::load_from_memory(&sum.picture).unwrap();
        assert_eq!(picture.width().max(picture.height()), SIDE);
        assert_eq!(sum.reading.problem, "");
    }

    #[test]
    fn a_photo_has_its_size_and_a_small_picture() {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(1200, 900).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let sum = all("image/png", &bytes.into_inner());
        assert_eq!(sum.reading.pixels, Some([1200, 900]));
        let picture = image::load_from_memory(&sum.picture).unwrap();
        assert_eq!((picture.width(), picture.height()), (320, 240));
    }

    #[test]
    fn letters_with_several_forms_become_one() {
        let sum = all("text/plain", "ﬁeld 1½ in".as_bytes());
        assert_eq!(sum.reading.words[0].words, "field 11⁄2 in");
        assert_eq!(all("text/csv", &[0xFF, 0xFE, b'a', 0]).reading.words[0].words, "a");
        assert_eq!(all("text/plain", &[b'3', 0xB0]).reading.words[0].words, "3°");
    }

    #[test]
    fn a_broken_file_has_a_problem() {
        for media in ["application/pdf", "image/jpeg", "application/vnd.ms-excel"] {
            assert_ne!(all(media, b"nothing of the kind").reading.problem, "", "{media}");
        }
    }
}
