// Collects object counts from the process under test for window measurements and the standalone observation probe.
import Foundation

/// Examines the objects each action introduces in a separate run so heap inspection time stays out of performance
/// acceptance checks. Reports the first four aggregate values.
func sampleObjects(_ pid: pid_t, after name: String, index: Int) throws {
    let counts = try liveCounts(pid)
    guard counts.prefix(4).allSatisfy({ $0 > 0 }) else { throw Check("application counts") }
    print("objects", name, index, counts[0], counts[1], counts[2], counts[3])
    fflush(stdout)
}

/// Returns the counts of system observation records and observation contexts, the count and byte size of app objects,
/// then the count of toolbar glass records. Counts the same types in the production app and the standalone native
/// control. The control doesn't link Layerglass, so its app object count should be zero.
func liveCounts(_ pid: pid_t) throws -> [Int] {
    let sample = Process()
    let output = Pipe()
    sample.executableURL = URL(fileURLWithPath: "/bin/sh")
    sample.arguments = [
        "-ec",
        """
        export LC_ALL=C
        /usr/bin/heap --noContent --quiet -s "$1" 2>/dev/null | /usr/bin/awk '
            $1~/^[0-9]+$/ && $2~/^[0-9]+$/ {
                if($4=="NSKeyValueDependency") d=$1
                if($4=="NSKeyValueDependencyContext") c=$1
                if($4~/Layerglass/){ n+=$1; b+=$2 }
                if($4=="SwiftUI.PlatformGlassInteractionState") g=$1
            } END { print d,c,n+0,b+0,g+0 }'
        """, "observe", String(pid),
    ]
    sample.standardOutput = output
    try sample.run()
    do { try waitUntil("heap", ready: { !sample.isRunning }) } catch {
        if sample.isRunning { sample.terminate() }
        throw error
    }
    let data = output.fileHandleForReading.readDataToEndOfFile()
    let counts = String(decoding: data, as: UTF8.self).split(whereSeparator: \.isWhitespace).compactMap { Int($0) }
    guard sample.terminationStatus == 0, counts.count == 5, counts.prefix(2).allSatisfy({ $0 > 0 })
    else { throw Check("objects") }
    return counts
}
