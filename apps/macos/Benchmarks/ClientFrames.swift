// Version text references for the two-window timer only. All samples stay inside the isolated guest and are released
// when the window closes.
import CoreGraphics

/// Compares both versions on a dedicated frame capture queue each time. Timed runs never use the current round's last
/// frame as the expected version.
struct ClientFrames {
    /// Keeps one verified warmup sample of the version region for each installation, desktop and CLI. Timed samples
    /// can't overwrite either reference.
    private var references = [String: [UInt8]]()

    /// The second line of the Overview heading shows the channel and version. Skips the 14-point card margin, 44-point
    /// logo, 12-point gap and navigation icon on the right.
    static func region(in card: CGRect) throws -> CGRect {
        let area = CGRect(x: (card.minX + 70).rounded(), y: card.midY.rounded(), width: 180, height: 22)
        guard card.contains(area), CGRect(x: 0, y: 0, width: 1280, height: 800).contains(card)
        else { throw Check("client subtitle bounds") }
        return area
    }

    /// Accessibility verifies the version and installation entry. Requires identical pixels before and after a pause so
    /// a frame that's still changing can't become the reference.
    mutating func remember(_ label: String, before: [UInt8], after: [UInt8]) throws {
        guard ["client:macOS", "client:npm"].contains(label), references[label] == nil else {
            throw Check("unexpected client reference")
        }
        guard !before.isEmpty, before == after else { throw Check("unstable client reference") }
        references[label] = after
    }

    /// Requires at least a 95% match both where new text appears and where old text disappears. This rules out blank
    /// cards and frames where the menu disappears. The first and last frames must also match their respective fixed
    /// references so a clipped final frame can't imply a shorter latency.
    func visibleTime(_ label: String, history: [(Double, [UInt8])], baseline: [UInt8], since earliest: Double) throws -> Double {
        let previous = label == "client:npm" ? "client:macOS" : "client:npm"
        guard let target = references[label], let source = references[previous], target.count == source.count,
            let end = history.last?.1, end.count == baseline.count, end.count >= target.count
        else { throw Check("missing client reference or frame") }
        let start = baseline.count - target.count
        let lighter = target.indices.filter { Int(target[$0]) - Int(source[$0]) >= 30 }
        let darker = target.indices.filter { Int(source[$0]) - Int(target[$0]) >= 30 }
        guard lighter.count >= 35, darker.count >= 35 else { throw Check("indistinct version references") }
        func matches(_ actual: [UInt8], _ expected: [UInt8]) -> Bool {
            guard actual.count == baseline.count else { return false }
            func enough(_ indices: [Int]) -> Bool {
                indices.count { abs(Int(actual[start + $0]) - Int(expected[$0])) < 20 } * 100 >= indices.count * 95
            }
            return enough(lighter) && enough(darker)
        }
        guard matches(baseline, source) else { throw Check("wrong initial version pixels") }
        guard matches(end, target) else { throw Check("wrong final version pixels") }
        for (ms, pixels) in history where ms >= earliest && matches(pixels, target) { return ms }
        throw Check("missing client frame")
    }

    /// Checks offline cases where the menu changes, the frame is a solid color, the title lacks ten pixels, the final
    /// frame reverts or the reference is for the opposite direction.
    static func checkTiming() throws {
        let dark = Array(repeating: UInt8(40), count: 80)
        let light = Array(repeating: UInt8(220), count: 80)
        let old = dark + dark + light
        let menu = light + dark + light
        let blank = light + light + light
        var partial = light + light + dark
        partial.replaceSubrange(230..<240, with: light.prefix(10))
        let final = light + light + dark
        var samples = ClientFrames()
        let desktop = dark + light
        let terminal = light + dark
        try samples.remember("client:macOS", before: desktop, after: desktop)
        try samples.remember("client:npm", before: terminal, after: terminal)
        let history: [(Double, [UInt8])] = [(30, menu), (50, blank), (95, partial), (125, final)]
        guard try samples.visibleTime("client:npm", history: history, baseline: old, since: 0) == 125,
            try samples.visibleTime("client:macOS", history: [(110, old)], baseline: final, since: 0) == 110
        else { throw Check("client timing") }
        for insufficient in [menu, blank, partial] {
            for frames in [[(95.0, insufficient)], [(75.0, final), (95.0, insufficient)]] {
                do {
                    _ = try samples.visibleTime("client:npm", history: frames, baseline: old, since: 0)
                } catch let error as Check where error.description == "wrong final version pixels" { continue }
                throw Check("missing client title accepted")
            }
        }
        do {
            _ = try samples.visibleTime("client:macOS", history: history, baseline: old, since: 0)
        } catch let error as Check where error.description == "wrong initial version pixels" { return }
        throw Check("wrong direction accepted")
    }
}

/// Both windows search for "trial". Checks the glyphs after the matching prefix so the other window's server name can't
/// count as this round's result.
struct ClientTitle {
    /// Each capture stream keeps only its own warmup sample of the suffix. It never saves the window's main content.
    private var reference = [UInt8]()
    /// Compares only the two sets of suffix pixels, checking strokes and gaps separately.
    private var ink = [Int]()
    private var gaps = [Int]()

    /// Establishes an independent reference on the first call. AX also checks the full server name, kind, selection
    /// state and tool name.
    mutating func verify(_ pixels: [UInt8], positions: [Int], warmup: Bool) throws {
        if warmup {
            guard reference.isEmpty else { throw Check("repeated search warmup") }
            reference = positions.map { pixels[$0] }
            guard let darkest = reference.min() else { throw Check("empty service suffix") }
            let cutoff = max(200, Int(darkest) + 45)
            ink = reference.indices.filter { Int(reference[$0]) >= cutoff }
            gaps = reference.indices.filter { Int(reference[$0]) <= cutoff - 45 }
            guard ink.count >= 10, gaps.count >= 10 else { throw Check("unreadable service suffix") }
        }
        guard matches(pixels, positions: positions) else { throw Check("unexpected service suffix") }
    }

    /// A matching title prefix doesn't prove the target has been drawn. Both the suffix strokes and the background
    /// between letters must be close to their respective warmup references.
    func matches(_ pixels: [UInt8], positions: [Int]) -> Bool {
        guard !reference.isEmpty, reference.count == positions.count else { return false }
        func enough(_ group: [Int]) -> Bool {
            group.count { abs(Int(pixels[positions[$0]]) - Int(reference[$0])) < 20 } * 100 >= group.count * 95
        }
        return enough(ink) && enough(gaps)
    }
}
