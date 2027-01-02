// The native system adapter passes the entire mount table to Rust. getfsstat(MNT_NOWAIT) reads cached kernel data
// without asking each file system for updates. See
// https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/getfsstat.2.html.
// Rust checks paths, so the adapter accepts no file path to read.

import Darwin
import Foundation

/// A stateless adapter that reads the mount table from the kernel cache. Any Rust reader thread can call it.
final class SystemMountedVolumes: MountedVolumes {
    /// Returns the full table or nil on failure. Rust stops the current read if it receives nil.
    func volumes() -> [MountedVolume]? {
        readMountedVolumes(using: Darwin.getfsstat)
    }
}

/// Reads the full mount table through the system interface supplied by `fetch`. Tests use an in-memory implementation
/// to verify that retries don't truncate the list.
func readMountedVolumes(
    using fetch: (UnsafeMutablePointer<statfs>?, Int32, Int32) -> Int32
) -> [MountedVolume]? {
    // Limit retries while mounts keep changing. If the buffer always fills up, we can't tell whether the table is
    // complete.
    let maximumAttempts = 4
    let count = fetch(nil, 0, MNT_NOWAIT)
    guard count >= 0 else { return nil }
    var capacity = Int(count) + 1
    let rowSize = MemoryLayout<statfs>.stride
    for _ in 0..<maximumAttempts {
        guard capacity <= Int(Int32.max) / rowSize else { return nil }
        var rows: [statfs] = .init(repeating: .init(), count: capacity)
        let written = rows.withUnsafeMutableBufferPointer { buffer in
            fetch(buffer.baseAddress, Int32(capacity * rowSize), MNT_NOWAIT)
        }
        guard written >= 0 else { return nil }
        if Int(written) < capacity {
            var volumes: [MountedVolume] = []
            volumes.reserveCapacity(Int(written))
            for row in rows.prefix(Int(written)) {
                let path = withUnsafeBytes(of: row.f_mntonname) { bytes -> Data? in
                    guard let end = bytes.firstIndex(of: 0), end > 0 else { return nil }
                    return Data(bytes[..<end])
                }
                guard let path else { return nil }
                volumes.append(MountedVolume(path: path, flags: row.f_flags))
            }
            return volumes
        }
        capacity *= 2
    }
    return nil
}

/// Uses the system mount table both in normal operation and in Release workflow tests.
func mountedVolumesForApp() -> any MountedVolumes { SystemMountedVolumes() }
