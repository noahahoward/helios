//! The text of a PDF and where each word stands, through PDFKit of macOS.
use crate::ffi::{O_NOFOLLOW, O_NONBLOCK};
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{
    files::File,
    table::{Pdf, PdfPage, Pdfs, Word},
};
use objc2::{class, msg_send, rc::Retained, rc::autoreleasepool, runtime::AnyObject};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSData, NSRange, NSString};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {
    /// Only asked for so that the system loads PDFKit.
    static PDFDocumentDidUnlockNotification: &'static NSString;
}

const MOST_PAGES: usize = 100;
const MOST_WORDS: usize = 3_000;
/// Larger files are not opened.
const LARGEST: u64 = 100_000_000;
/// `kPDFDisplayBoxCropBox`: what is seen of the page.
const SEEN: isize = 1;

#[derive(Clone, Copy, Default)]
pub struct MacPdfs;

/// Where each word begins and how long it is, counted as the system counts: in UTF-16.
fn ranges(text: &str) -> Vec<(NSRange, &str)> {
    let mut at = 0;
    let mut found = vec![];
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        if !word.is_empty() {
            found.push((NSRange::new(at, word.encode_utf16().count()), word));
        }
        at += piece.encode_utf16().count();
    }
    found
}

/// What is in the file that was found. It is opened once, and everything is asked of what was opened, so that nothing put
/// in its place meanwhile is read.
fn content(file: &File, most: u64) -> Result<Vec<u8>> {
    let problem = |code| Problem::about(code, file.name());
    let opened = fs::OpenOptions::new().read(true).custom_flags(O_NOFOLLOW | O_NONBLOCK).open(&file.path).map_err(|why| {
        // A link in its place makes the opening fail.
        let is_there = fs::symlink_metadata(&file.path).is_ok();
        problem(if why.kind() == std::io::ErrorKind::NotFound && !is_there { ErrorCode::FileNotFound } else { ErrorCode::TargetChanged })
    })?;
    let data = opened.metadata().map_err(|_| problem(ErrorCode::FileNotReadable))?;
    if (data.dev(), data.ino()) != file.which {
        return Err(problem(ErrorCode::TargetChanged));
    }
    if !data.is_file() || data.len() > most {
        return Err(problem(ErrorCode::FileNotReadable));
    }
    let mut bytes = vec![];
    opened.take(most + 1).read_to_end(&mut bytes).map_err(|_| problem(ErrorCode::FileNotReadable))?;
    if bytes.len() as u64 > most { Err(problem(ErrorCode::FileNotReadable)) } else { Ok(bytes) }
}

/// # Safety
/// `page` is a PDFPage.
unsafe fn page(page: &AnyObject) -> PdfPage {
    // SAFETY: the signatures are those of PDFPage and PDFSelection, and every range lies within the text of the page.
    unsafe {
        let text: Option<Retained<NSString>> = msg_send![page, string];
        let text = text.map(|text| text.to_string()).unwrap_or_default();
        let seen: CGRect = msg_send![page, boundsForBox: SEEN];
        let mut words = vec![];
        for (range, word) in ranges(&text).into_iter().take(MOST_WORDS) {
            let selection: Option<Retained<AnyObject>> = msg_send![page, selectionForRange: range];
            let Some(selection) = selection else { continue };
            let bounds: CGRect = msg_send![&*selection, boundsForPage: page];
            words.push(Word {
                text: word.to_string(),
                x: bounds.origin.x - seen.origin.x,
                // The system counts from the bottom up.
                y: seen.origin.y + seen.size.height - bounds.origin.y - bounds.size.height,
                width: bounds.size.width,
                height: bounds.size.height,
            });
        }
        PdfPage { text, words }
    }
}

impl Pdfs for MacPdfs {
    fn read(&self, file: &File) -> Result<Pdf> {
        let unreadable = || Problem::about(ErrorCode::FileNotReadable, file.name());
        let bytes = content(file, LARGEST)?;
        autoreleasepool(|_| {
            // SAFETY: the signatures are those of PDFDocument. `init` gives nothing back for what is no PDF.
            unsafe {
                std::hint::black_box(PDFDocumentDidUnlockNotification);
                let data = NSData::with_bytes(&bytes);
                let document: objc2::rc::Allocated<AnyObject> = msg_send![class!(PDFDocument), alloc];
                let document: Option<Retained<AnyObject>> = msg_send![document, initWithData: &*data];
                let document = document.ok_or_else(unreadable)?;
                let locked: bool = msg_send![&*document, isLocked];
                if locked {
                    return Err(unreadable());
                }
                let count: usize = msg_send![&*document, pageCount];
                let mut pages = vec![];
                for place in 0..count.min(MOST_PAGES) {
                    autoreleasepool(|_| {
                        let found: Option<Retained<AnyObject>> = msg_send![&*document, pageAtIndex: place];
                        pages.push(found.map(|found| page(&found)).unwrap_or_default());
                    });
                }
                Ok(Pdf { pages, left_out: count.saturating_sub(MOST_PAGES) })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{files::read, text};
    use helios_platform::table::tables;
    use objc2_foundation::NSURL;
    use std::{ffi::c_void, os::unix::ffi::OsStrExt, path::Path};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPDFContextCreateWithURL(url: *const c_void, page: *const CGRect, facts: *const c_void) -> *mut c_void;
        fn CGPDFContextBeginPage(context: *mut c_void, facts: *const c_void);
        fn CGPDFContextEndPage(context: *mut c_void);
        fn CGPDFContextClose(context: *mut c_void);
        fn CGContextSelectFont(context: *mut c_void, name: *const u8, size: f64, encoding: i32);
        fn CGContextShowTextAtPoint(context: *mut c_void, x: f64, y: f64, text: *const u8, length: usize);
        fn CGContextRelease(context: *mut c_void);
    }

    /// One page for each list of words, each with where it stands.
    fn draw(path: &Path, pages: &[&[(f64, f64, &str)]]) {
        let url = NSURL::fileURLWithPath(&text(std::str::from_utf8(path.as_os_str().as_bytes()).unwrap()));
        let sheet = CGRect::new(objc2_core_foundation::CGPoint::new(0.0, 0.0), objc2_core_foundation::CGSize::new(600.0, 800.0));
        // SAFETY: an NSURL is a CFURL, the context is released once, and every text ends where its length says.
        unsafe {
            let context = CGPDFContextCreateWithURL((&raw const *url).cast(), &raw const sheet, std::ptr::null());
            assert!(!context.is_null());
            for words in pages {
                CGPDFContextBeginPage(context, std::ptr::null());
                CGContextSelectFont(context, c"Helvetica".as_ptr().cast(), 14.0, 1);
                for (x, y, word) in *words {
                    CGContextShowTextAtPoint(context, *x, *y, word.as_ptr(), word.len());
                }
                CGPDFContextEndPage(context);
            }
            CGPDFContextClose(context);
            CGContextRelease(context);
        }
    }

    #[test]
    fn reads_the_text_and_finds_a_table() {
        let folder = std::env::temp_dir().join(format!("helios-pdf-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("sales.pdf");
        let mut table = vec![(60.0, 740.0, "Sales of the year")];
        for (row, cells) in [["Item", "Unit price", "Count"], ["Tea", "2.50", "120"], ["Coffee", "3.00", "85"], ["Juice", "4.10", "7"]].iter().enumerate() {
            for (column, cell) in cells.iter().enumerate() {
                table.push((60.0 + 160.0 * column as f64, 660.0 - 24.0 * row as f64, cell));
            }
        }
        draw(&path, &[&table, &[]]);
        let pdf = read(&path).map(|file| MacPdfs.read(&file));
        fs::write(folder.join("not.pdf"), "no PDF").unwrap();
        let not = read(&folder.join("not.pdf")).map(|file| MacPdfs.read(&file));
        fs::remove_dir_all(&folder).unwrap();

        let pdf = pdf.unwrap().unwrap();
        assert_eq!((pdf.pages.len(), pdf.left_out), (2, 0));
        assert!(pdf.pages[0].text.contains("Sales of the year") && pdf.pages[1].text.trim().is_empty(), "{:?}", pdf.pages);
        let found = tables(&pdf.pages[0].words);
        assert_eq!(found.len(), 1, "{:?}", pdf.pages[0].words);
        assert_eq!(found[0].as_tabs(false), "Item\tUnit price\tCount\nTea\t2.50\t120\nCoffee\t3.00\t85\nJuice\t4.10\t7");
        assert_eq!(not.unwrap().map_err(|problem| problem.code), Err(ErrorCode::FileNotReadable));
    }

    #[test]
    fn nothing_else_is_read_in_its_place() {
        let folder = std::env::temp_dir().join(format!("helios-pdf-swap-{}", std::process::id()));
        fs::create_dir_all(folder.join("folder.pdf")).unwrap();
        let (path, moved, other) = (folder.join("a.pdf"), folder.join("moved.pdf"), folder.join("other.pdf"));
        fs::write(&path, "mine").unwrap();
        fs::write(&other, "other").unwrap();
        let file = read(&path).unwrap();
        let code = |file: &File, most| content(file, most).map_err(|problem| problem.code);
        let mine = code(&file, 4);
        let large = code(&file, 3);
        let not_a_file = code(&read(&folder.join("folder.pdf")).unwrap(), 1000);
        fs::rename(&path, &moved).unwrap();
        let gone = code(&file, 100);
        // A link, also one to the very same file.
        std::os::unix::fs::symlink(&moved, &path).unwrap();
        let linked = code(&file, 100);
        fs::remove_file(&path).unwrap();
        fs::rename(&other, &path).unwrap();
        let swapped = code(&file, 100);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(mine, Ok(b"mine".to_vec()));
        assert_eq!((large, not_a_file), (Err(ErrorCode::FileNotReadable), Err(ErrorCode::FileNotReadable)));
        assert_eq!((gone, linked, swapped), (Err(ErrorCode::FileNotFound), Err(ErrorCode::TargetChanged), Err(ErrorCode::TargetChanged)));
    }

    #[test]
    fn words_are_counted_in_utf16() {
        let found = ranges("Ä 😀x  b\n");
        assert_eq!(found, [(NSRange::new(0, 1), "Ä"), (NSRange::new(2, 3), "😀x"), (NSRange::new(7, 1), "b")]);
    }
}
