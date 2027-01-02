//! Reads local files in sections for the source detail pane. Each read checks the target and
//! version against the snapshot and uses its own descriptor.

use crate::fs::read_scope::MAX_FILE_BYTES;
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

use crate::fs::read_scope::FileType;

use super::file::{FileStamp, Read, opened};
use crate::model::{FilePage, FileState, Lang};
use crate::{Error, fs::disk, fs::paths, fs::read_scope, redact, sources::text};

/// Maximum raw bytes returned per read, plus any bytes needed to complete the last UTF-8 character.
const PAGE_BYTES: u64 = 32 * 1024;

/// Grants access to original credential text only for a regular file of this name in the tool's
/// settings directory. Links to other locations can't transfer that access.
fn open_private(path: &Path) -> Option<(File, FileStamp)> {
    let _fresh = disk::Remembering::pause();
    let name = path.file_name()?;
    if !matches!(name.to_str()?, "auth.json" | ".credentials.json") {
        return None;
    }
    let expected = paths::real_dir(path.parent()?)?.join(name);
    if text::sensitive(expected.parent()?) || disk::is_link(path) {
        return None;
    }
    let mut entries = read_scope::Entries::default();
    let (real, _) = paths::follow_existing(path, &mut entries).ok()?;
    if real != expected {
        return None;
    }
    let handle = entries.open(&real, FileType::RegularFile).ok()?;
    let stamp = FileStamp::from_file(real, &handle).ok()?;
    Some((handle, stamp))
}

/// Registers known native credential files during a scan by reading only their attributes. Neither
/// search nor the ordinary full-text interface can access the body.
pub(crate) fn private_metadata(path: &Path) -> Option<Read> {
    let (_, stamp) = open_private(path)?;
    Some(Read::blocked(FileState::PrivateText, stamp.size).with_stamp(stamp))
}

/// Moves the start of a fixed-size page forward to a UTF-8 character boundary. Adjacent pages make
/// the same adjustment so joining them neither loses nor duplicates characters.
fn boundary(bytes: &[u8], mut at: usize) -> usize {
    while bytes.get(at).is_some_and(|byte| byte & 0xc0 == 0x80) {
        at += 1
    }
    at
}

/// Checks the snapshot's file identity before reading a page. A page alone can't establish the
/// bounds of multiline secrets. Mask private pages in full. For large ordinary files, mask the
/// whole page unless a prefix check permits line-by-line masking of text or Markdown. Small
/// ordinary files use full-file parsing for masking. Even on reveal, check the file prefix and
/// parse small nonprivate JSON5 files in full.
pub(crate) fn file_page(
    path: &Path,
    stamp: &FileStamp,
    private: bool,
    index: u64,
    reveal: bool,
    prefix: &Mutex<super::PlainPrefix>,
) -> Result<FilePage, Error> {
    // Use fixed error descriptions here. The caller can identify the source from masked file
    // metadata.
    let changed = || Error::FileChanged {
        path: String::new(),
    };
    let not_text = || Error::NotText {
        path: String::new(),
    };
    let (mut handle, before) = if private {
        open_private(path)
    } else {
        opened(path).ok()
    }
    .ok_or_else(changed)?;
    if &before != stamp {
        return Err(changed());
    }
    let count = before.size.div_ceil(PAGE_BYTES).max(1);
    if index >= count {
        return Err(not_text());
    }
    let start = index * PAGE_BYTES;
    let lang = text::lang(path);
    let raw = if !private && before.size <= MAX_FILE_BYTES && (!reveal || lang == Lang::Json5) {
        // If no configuration item references a small resource, wait for a click before parsing it.
        // This avoids slowing down scans of hundreds of skills.
        let mut bytes = Vec::new();
        (&handle)
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| not_text())?;
        if bytes.len() as u64 != before.size {
            return Err(changed());
        }
        let all = std::str::from_utf8(&bytes).map_err(|_| not_text())?;
        if all.contains('\0') {
            return Err(not_text());
        }
        let left = boundary(&bytes, start as usize);
        let right = boundary(&bytes, ((start + PAGE_BYTES).min(before.size)) as usize);
        let (parsed, ranges) = crate::sources::parse(lang, all);
        if lang == Lang::Json5 && matches!(parsed, Some(Err(_))) {
            return Err(not_text());
        }
        let mut shown = String::new();
        let mut at = left;
        for range in ranges
            .into_iter()
            .filter(|range| !reveal && range.end > left && range.start < right)
        {
            shown.push_str(&all[at..range.start.max(left)]);
            shown.push_str(redact::MASK);
            at = range.end.min(right);
        }
        shown.push_str(&all[at..right]);
        shown
    } else {
        // Check a short prefix for binary content, then check UTF-8 and NUL in chunks to bound
        // memory use even for large files.
        let mut header = Vec::new();
        (&handle)
            .take(8192)
            .read_to_end(&mut header)
            .map_err(|_| not_text())?;
        if header.contains(&0) {
            return Err(not_text());
        }
        handle
            .seek(SeekFrom::Start(start))
            .map_err(|_| not_text())?;
        let mut bytes = Vec::new();
        (&handle)
            .take(PAGE_BYTES + 3)
            .read_to_end(&mut bytes)
            .map_err(|_| not_text())?;
        let left = boundary(&bytes, 0);
        let right = boundary(&bytes, bytes.len().min(PAGE_BYTES as usize));
        let page = std::str::from_utf8(&bytes[left..right]).map_err(|_| not_text())?;
        if page.contains('\0') {
            return Err(not_text());
        }
        if reveal || page.is_empty() {
            page.to_owned()
        } else if !private
            && matches!(lang, Lang::Text | Lang::Markdown)
            && prefix
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ordinary_through(&handle, start + right as u64)
        {
            let at = start + left as u64;
            let mut previous = [0];
            let begins_line = at == 0
                || (super::read_at(&handle, &mut previous, at - 1).ok() == Some(1)
                    && previous[0] == b'\n');
            super::plain_pages::complete_lines(page, begins_line, index + 1 == count)
        } else {
            redact::MASK.to_owned()
        }
    };
    // Withhold the bytes from the interface if the file is overwritten, the inode changes, or a
    // link is redirected during the read.
    if FileStamp::from_file(before.real.clone(), &handle).map_err(|_| changed())? != before
        || (if private {
            open_private(path)
        } else {
            opened(path).ok()
        })
        .is_none_or(|(_, after)| after != before)
    {
        return Err(changed());
    }
    Ok(FilePage {
        path: String::new(),
        index,
        count,
        masked: !reveal && (private || raw.contains(redact::MASK)),
        text: raw,
    })
}
