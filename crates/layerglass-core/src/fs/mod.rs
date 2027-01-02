//! Restricted local file system operations for source registration, tool readers, and scanners.

/// Checks what a path represents on disk and caches lookups during a scan.
pub(crate) mod disk;
/// Determines where to read, formats paths for display, and follows symbolic links step by step
/// without accessing network locations.
pub(crate) mod paths;
/// The mount table for each read. Stops path traversal before it enters a remote volume or a cloud
/// placeholder.
pub(crate) mod read_scope;
/// Discovers configuration according to each tool's directory rules and records locations that
/// couldn't be checked.
pub(crate) mod walk;
