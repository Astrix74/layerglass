//! Shared disk read restrictions for text, plists, and metadata-only sources. Checks the real path,
//! mount status, and credential rules before reading a limited number of bytes as needed. Metadata
//! reads stop after obtaining the file size. Text reads also check UTF-8 and binary markers.

use std::fs::File;
#[cfg(unix)]
use std::fs::Metadata;
use std::io::{BufRead as _, Read as _};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use super::sensitive;
use crate::fs::read_scope::MAX_FILE_BYTES;
use crate::model::FileState;

/// Number of initial bytes to check for null bytes or invalid UTF-8.
const SNIFF_BYTES: usize = 8192;

/// The source and version obtained from the same descriptor during a disk read. The path
/// distinguishes redirected links.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub real: PathBuf,
    /// The device and inode on Unix, or the volume serial number and file index on Windows.
    identity: (u64, u64),
    pub(crate) size: u64,
    /// Modification and status change times, including fractional seconds.
    #[cfg(unix)]
    times: (i64, i64, i64, i64),
    /// Windows FILETIME already includes fractional seconds. Preserves the raw write and creation
    /// times.
    #[cfg(windows)]
    times: (u64, u64),
}

impl FileStamp {
    /// Gets the Unix file version from the open handle.
    #[cfg(unix)]
    pub(crate) fn from_file(real: PathBuf, file: &File) -> std::io::Result<Self> {
        Ok(Self::new(real, &file.metadata()?))
    }
    /// Gets the volume, file index, and raw FILETIME values from the same file handle.
    #[cfg(windows)]
    pub(crate) fn from_file(real: PathBuf, file: &File) -> std::io::Result<Self> {
        let info = winapi_util::file::information(file)?;
        let write = info
            .last_write_time()
            .ok_or_else(crate::fs::read_scope::denied)?;
        let created = info
            .creation_time()
            .ok_or_else(crate::fs::read_scope::denied)?;
        Ok(Self {
            real,
            identity: (info.volume_serial_number(), info.file_index()),
            size: info.file_size(),
            times: (write, created),
        })
    }
    /// Gets the identity and version from the actual descriptor without querying the path on disk
    /// again.
    #[cfg(unix)]
    pub(crate) fn new(real: PathBuf, metadata: &Metadata) -> Self {
        Self {
            real,
            identity: (metadata.dev(), metadata.ino()),
            size: metadata.len(),
            times: (
                metadata.mtime(),
                metadata.mtime_nsec(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        }
    }

    /// Uses stable disk object identity to detect replacement even when file contents match.
    pub(crate) fn object_version(&self) -> String {
        format!("{}:{}", self.identity.0, self.identity.1)
    }

    /// Entries for the same disk object share credential protection. This identifier is internal to
    /// the current scan.
    pub(crate) fn identity(&self) -> (u64, u64) {
        self.identity
    }

    /// Paged files have no full text available for comparison. The version includes the size and
    /// both timestamps checked individually when opening a page.
    pub(crate) fn page_version(&self) -> String {
        format!("{}:{}:{:?}", self.object_version(), self.size, self.times)
    }

    /// Compares the link target and file object identity. Content versions are checked separately.
    pub(crate) fn same_object(&self, other: &Self) -> bool {
        self.identity == other.identity && self.real == other.real
    }

    /// In the common case where the original path crosses no symbolic links, Darwin can query
    /// metadata for the entire path at once while forbidding all symbolic link traversal.
    pub(crate) fn is_current(&self, path: &Path) -> bool {
        self.matches_path(path, || stamp(path))
    }

    /// Uses the system query that disallows symbolic links anywhere in an ordinary path. For links
    /// and on other systems, revalidates through the caller's file or directory reader.
    pub(crate) fn matches_path(&self, path: &Path, inspect: impl FnOnce() -> Option<Self>) -> bool {
        #[cfg(not(target_os = "macos"))]
        let _ = path;
        #[cfg(target_os = "macos")]
        if path == self.real && crate::fs::read_scope::allows(path) {
            // AT_SYMLINK_NOFOLLOW_ANY comes from sys/fcntl.h in the Darwin SDK.
            let flags = rustix::fs::AtFlags::SYMLINK_NOFOLLOW
                | rustix::fs::AtFlags::from_bits_retain(0x0800);
            if let Ok(stat) = rustix::fs::statat(rustix::fs::CWD, path, flags) {
                return !crate::fs::read_scope::dataless_flags(stat.st_flags)
                    && (u64::from(stat.st_dev.cast_unsigned()), stat.st_ino) == self.identity
                    && u64::try_from(stat.st_size).ok() == Some(self.size)
                    && (
                        stat.st_mtime,
                        stat.st_mtime_nsec,
                        stat.st_ctime,
                        stat.st_ctime_nsec,
                    ) == self.times;
            }
        }
        inspect().as_ref() == Some(self)
    }
}

/// Text read from a source or the reason no text is available.
pub(crate) struct Read {
    /// Whether the read produced text or why it couldn't.
    pub state: FileState,
    /// Text with normalized line endings. Empty for non-text states.
    pub text: String,
    /// The original byte count from the file attributes, or 0 if the size is unavailable.
    pub bytes: u64,
    /// The disk object actually read. System preferences have no disk file identity.
    pub stamp: Option<FileStamp>,
    /// The body hasn't been read yet. Reading waits until the file is opened or searched.
    pub later: bool,
}

impl Read {
    /// A result containing only status and size. The original text stays out of subsequent parsing.
    pub(crate) fn blocked(state: FileState, bytes: u64) -> Self {
        Self {
            state,
            text: String::new(),
            bytes,
            stamp: None,
            later: false,
        }
    }

    /// Records only the version now and defers reading the body until the file is opened or
    /// searched. Files large enough to require paging are an exception.
    pub(crate) fn later(stamp: FileStamp) -> Self {
        let fits = stamp.size <= MAX_FILE_BYTES;
        let state = if fits {
            FileState::Text
        } else {
            FileState::TooLarge
        };
        Self {
            later: fits,
            ..Self::blocked(state, stamp.size).with_stamp(stamp)
        }
    }

    /// Normalizes line endings in validated text while retaining the original byte size.
    pub(crate) fn text(text: String, bytes: u64) -> Self {
        Self {
            state: FileState::Text,
            text: if text.contains('\r') {
                text.replace("\r\n", "\n").replace('\r', "\n")
            } else {
                text
            },
            bytes,
            stamp: None,
            later: false,
        }
    }

    /// Attaches the object's identity from the same file read.
    pub(crate) fn with_stamp(mut self, stamp: FileStamp) -> Self {
        self.stamp = Some(stamp);
        self
    }
}

/// Confirms that the real path points to a regular local file and checks both the original and real
/// paths against credential rules.
fn checked(
    path: &Path,
    entries: &mut crate::fs::read_scope::Entries,
) -> Result<(PathBuf, crate::fs::read_scope::Stat), Read> {
    let expected = crate::fs::disk::remembering().then(|| crate::fs::paths::follow(path));
    let _fresh = crate::fs::disk::Remembering::pause();
    let Ok((real, stat)) = crate::fs::paths::follow_existing(path, entries) else {
        return Err(Read::blocked(FileState::Unreadable, 0));
    };
    // The scan checked scope at the recorded location. If the link now points elsewhere, skip the
    // read and wait for the watcher to trigger another scan.
    if expected.is_some_and(|expected| expected.as_ref() != Some(&real)) {
        return Err(Read::blocked(FileState::Unreadable, 0));
    }
    if crate::fs::read_scope::kind(&stat) != crate::fs::read_scope::FileType::RegularFile {
        return Err(Read::blocked(FileState::Unreadable, 0));
    }
    if sensitive(path) || sensitive(&real) {
        return Err(Read::blocked(FileState::Sensitive, 0));
    }
    Ok((real, stat))
}

/// Opens a regular file and obtains its identity, size, and contents from the same descriptor.
pub(crate) fn opened(path: &Path) -> Result<(File, FileStamp), Read> {
    let mut entries = crate::fs::read_scope::Entries::default();
    let (real, _) = checked(path, &mut entries)?;
    open_resolved(real, entries)
}

/// Both ordinary sources and resource previews retain the resolved parent directory and target
/// identity.
fn open_resolved(
    real: PathBuf,
    mut entries: crate::fs::read_scope::Entries,
) -> Result<(File, FileStamp), Read> {
    let unreadable = |_| Read::blocked(FileState::Unreadable, 0);
    let file = entries
        .open(&real, crate::fs::read_scope::FileType::RegularFile)
        .map_err(unreadable)?;
    let stamp = FileStamp::from_file(real, &file).map_err(unreadable)?;
    Ok((file, stamp))
}

/// Checks the disk version of indexed text using metadata alone.
pub(crate) fn stamp(path: &Path) -> Option<FileStamp> {
    opened(path).ok().map(|(_, stamp)| stamp)
}

/// Reads the entire file within a size limit. Discards the content before parsing if the file
/// changes during the read.
pub(crate) fn bytes(path: &Path) -> Result<(Vec<u8>, FileStamp), Read> {
    let (file, before) = opened(path)?;
    read_bytes(file, Vec::new(), sized(before)?)
}

/// Confirms that the file is within the size limit.
fn sized(stamp: FileStamp) -> Result<FileStamp, Read> {
    if stamp.size > MAX_FILE_BYTES {
        return Err(Read::blocked(FileState::TooLarge, stamp.size).with_stamp(stamp));
    }
    Ok(stamp)
}

/// Reads all bytes of a text file. Stops early if the beginning identifies a binary file.
fn text_bytes(file: File, before: FileStamp) -> Result<(Vec<u8>, FileStamp), Read> {
    let before = sized(before)?;
    let start = text_start(&file, &before)?;
    read_bytes(file, start, before)
}

/// Reads the beginning of the file to check that it isn't binary.
fn text_start(file: &File, stamp: &FileStamp) -> Result<Vec<u8>, Read> {
    let mut start = Vec::new();
    if file
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut start)
        .is_err()
    {
        return Err(Read::blocked(FileState::Unreadable, stamp.size));
    }
    // A cutoff in the middle of a character doesn't count as an encoding error.
    let broken = std::str::from_utf8(&start).is_err_and(|error| error.error_len().is_some());
    // A binary plist may have null bytes only later in the file.
    let plist = start.starts_with(crate::redact::BINARY_PLIST.as_bytes());
    if broken || plist || start.contains(&0) {
        return Err(Read::blocked(FileState::Binary, stamp.size).with_stamp(stamp.clone()));
    }
    Ok(start)
}

/// Continues from `bytes` to the end of the file. Root paths and direct children use the same read
/// limit and version check after reading.
fn read_bytes(
    file: File,
    mut bytes: Vec<u8>,
    before: FileStamp,
) -> Result<(Vec<u8>, FileStamp), Read> {
    if (&file)
        .take(MAX_FILE_BYTES + 1 - bytes.len() as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Err(Read::blocked(FileState::Unreadable, before.size));
    }
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Read::blocked(FileState::TooLarge, bytes.len() as u64));
    }
    if FileStamp::from_file(before.real.clone(), &file)
        .ok()
        .as_ref()
        != Some(&before)
    {
        return Err(Read::blocked(FileState::Unreadable, before.size));
    }
    Ok((bytes, before))
}

/// Reads as text, using the same bytes for binary detection and line ending normalization.
pub(crate) fn read(path: &Path) -> Read {
    decode(opened(path).and_then(|(file, stamp)| text_bytes(file, stamp)))
}

/// Reads only regular files still inside the resource root. Returns no result if a member is
/// outside the root or its location can't be verified.
pub(crate) fn read_member(path: &Path, root: &Path) -> Option<Read> {
    preview_member(path, root, MAX_FILE_BYTES)
}

/// Works like [`read_member`] but checks just the prefix of files over `limit` and defers the full
/// read until opening or searching. Files over `MAX_FILE_BYTES` require paging.
pub(crate) fn preview_member(path: &Path, root: &Path, limit: u64) -> Option<Read> {
    let (real, entries) = crate::fs::paths::resource_member(
        path,
        root,
        crate::fs::read_scope::FileType::RegularFile,
    )?;
    if super::private_resource(real.strip_prefix(root).ok()?) {
        return None;
    }
    if sensitive(path) || sensitive(&real) {
        return Some(Read::blocked(FileState::Sensitive, 0));
    }
    let read = open_resolved(real, entries).and_then(|(file, stamp)| {
        if stamp.size <= limit || stamp.size > MAX_FILE_BYTES {
            return text_bytes(file, stamp);
        }
        text_start(&file, &stamp)?;
        Err(Read::later(stamp))
    });
    Some(decode(read))
}

/// Reads a direct child of the resource root using the directory opened for this request. Falls
/// back to component-by-component resolution for links and unverified entries. Checks mount and
/// credential rules separately for the entry and real location. Uses the same directory descriptor
/// to verify the child's identity before and after opening.
#[cfg(unix)]
pub(crate) fn read_child(path: &Path, real_root: &Path, directory: &File) -> Option<Read> {
    let name = path.file_name()?;
    let real = real_root.join(name);
    if !crate::fs::read_scope::allows(path)
        || !crate::fs::read_scope::allows(&real)
        || sensitive(path)
        || sensitive(&real)
    {
        return None;
    }
    let file = crate::fs::read_scope::open_local_entry(directory, name).ok()?;
    let stamp = FileStamp::from_file(real, &file).ok()?;
    Some(decode(text_bytes(file, stamp)))
}

/// Applies the same encoding and line ending rules to every entry point.
fn decode(result: Result<(Vec<u8>, FileStamp), Read>) -> Read {
    let (bytes, stamp) = match result {
        Ok(read) => read,
        Err(read) => return read,
    };
    let size = bytes.len() as u64;
    match String::from_utf8(bytes) {
        Ok(text) => Read::text(text, size),
        Err(_) => Read::blocked(FileState::Binary, size),
    }
    .with_stamp(stamp)
}

/// Gets file status and size for plugin binary directories. Never returns file contents.
pub(crate) fn metadata_only(path: &Path) -> Read {
    let mut entries = crate::fs::read_scope::Entries::default();
    let metadata = match checked(path, &mut entries) {
        Ok((_, metadata)) => metadata,
        Err(read) => return read,
    };
    Read::blocked(
        FileState::Binary,
        metadata.st_size.try_into().unwrap_or_default(),
    )
}

/// Extracts an index from a buffered local file stream. Reads only bytes present at open time and
/// uses the same regular file and credential checks as `read`. The `parse` callback returns the
/// required fields. Discards the result if the source is replaced or modified during the read.
pub(crate) fn read_stream<T>(
    path: &Path,
    parse: impl FnOnce(std::io::BufReader<std::io::Take<File>>) -> Option<T>,
) -> Option<T> {
    let (file, before) = opened(path).ok()?;
    let value = parse(std::io::BufReader::new(file.take(before.size)))?;
    before.is_current(path).then_some(value)
}

/// Reads up to `limit` bytes from the start of a file. Session indexing can read the beginning of
/// large files with the same path and credential checks as a full read.
pub(crate) fn read_start(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let (file, _) = opened(path).ok()?;
    let mut start = Vec::with_capacity(limit);
    file.take(limit as u64).read_to_end(&mut start).ok()?;
    Some(start)
}

/// Reads up to `limit` bytes of the first line, excluding the newline. First lines vary widely in
/// length across session logs, so reading stops at the newline.
pub(crate) fn first_line(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let (file, _) = opened(path).ok()?;
    let mut line = Vec::new();
    std::io::BufReader::new(file.take(limit as u64))
        .read_until(b'\n', &mut line)
        .ok()?;
    line.pop_if(|byte| *byte == b'\n');
    Some(line)
}

/// Checks for NUL at the start of a file to identify a program. Returns false for missing files and
/// credential files. A full read reports the specific status.
pub(crate) fn starts_binary(path: &Path) -> bool {
    read_start(path, SNIFF_BYTES).is_some_and(|start| start.contains(&0))
}
