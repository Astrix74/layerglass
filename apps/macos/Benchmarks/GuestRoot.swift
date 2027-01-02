// Shared guest entry point for external timers. Checks that the executable is in this run's temporary directory on a
// virtual Mac. Arguments can't select the home folder.
import Darwin
import Foundation

/// Returns the original directory URL so callers can compare paths with HOME. Foundation normalizes /private/tmp to
/// /tmp, so both sides need normalization when comparing actual parent directories.
func guestRoot() -> URL? {
    let executable = URL(fileURLWithPath: CommandLine.arguments[0])
    let root = executable.deletingLastPathComponent()
    var virtual: Int32 = 0
    var size = MemoryLayout<Int32>.size
    guard sysctlbyname("kern.hv_vmm_present", &virtual, &size, nil, 0) == 0, virtual == 1 else { return nil }
    let temporary = URL(fileURLWithPath: "/private/tmp").resolvingSymlinksInPath()
    let resolved = root.resolvingSymlinksInPath()
    guard resolved.lastPathComponent == root.lastPathComponent,
        resolved.deletingLastPathComponent().path == temporary.path,
        root.path.range(of: #"^/private/tmp/layerglass-check\.[a-zA-Z0-9]+$"#, options: .regularExpression) != nil
    else { return nil }
    return root
}
