// Use in-memory getfsstat responses to check table growth, failures, path bytes, and background threads in the native
// adapter without querying the Mac running the tests.

import Darwin
import Foundation

/// Creates an in-memory mount entry that preserves the original path bytes.
private func mount(_ path: [UInt8], flags: UInt32) -> statfs {
    var row = statfs()
    row.f_flags = flags
    withUnsafeMutableBytes(of: &row.f_mntonname) { bytes in
        bytes.copyBytes(from: path + [0])
    }
    return row
}

/// Runs all native mount table reader checks from the bridge test entry point.
func checkMountedVolumeReader() {
    let local = mount(Array("/".utf8), flags: UInt32(MNT_LOCAL))
    let remote = mount(Array("/Volumes/remote".utf8), flags: 0)
    let opaque = mount([47, 255], flags: 0)
    var calls = 0
    let rows = readMountedVolumes { buffer, bytes, flags in
        check(flags == MNT_NOWAIT, "the cached mount table is requested")
        calls += 1
        guard let buffer else { return 1 }
        let capacity = Int(bytes) / MemoryLayout<statfs>.stride
        if capacity < 3 {
            buffer[0] = local
            buffer[1] = remote
            return Int32(capacity)
        }
        buffer[0] = local
        buffer[1] = remote
        buffer[2] = opaque
        return 3
    }
    check(calls == 3, "a full buffer is retried")
    check(rows?.count == 3, "the complete mount table is returned")
    check(rows?[1].flags == 0, "remote rows are preserved")
    check(rows?[2].path == Data([47, 255]), "invalid UTF-8 bytes are preserved")
    check(readMountedVolumes { _, _, _ in -1 } == nil, "query failure returns nil")
    check(readMountedVolumes { buffer, _, _ in buffer == nil ? 1 : -1 } == nil, "fetch failure returns nil")
    check(readMountedVolumes { buffer, bytes, _ in
        buffer == nil ? 1 : bytes / Int32(MemoryLayout<statfs>.stride)
    } == nil, "a table that keeps filling the buffer is refused")
    check(readMountedVolumes { buffer, _, _ in
        guard let buffer else { return 1 }
        buffer[0] = statfs()
        return 1
    } == nil, "an empty mount path is refused")
    check(readMountedVolumes { _, _, _ in 0 }?.isEmpty == true, "an empty table reaches Rust for rejection")
}
