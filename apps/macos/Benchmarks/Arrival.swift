// Find the first frame where new content in the target region is readable. Page transitions and opening details animate
// the content from a slight offset and lower opacity. Comparing individual points with the last frame would only tell
// us when the animation settles.
import CoreGraphics

/// The target region for one action. It measures only brightness at the sample points and uses totals across the whole
/// region, so shifts of a few points don't affect the result.
struct Arrival {
    /// The maximum distance the app's animations travel. The detail column slides 24 points in from the right and the
    /// page moves up 4 points from below. The region extends 24 points to the right and 4 points down. These values
    /// need to stay in sync with `Layout.panelArrival` and `Layout.tightSpacing`.
    private static let travel = CGSize(width: 24, height: 4)
    /// The minimum fraction of the final stroke contrast and total change required for new content to count as visible.
    /// The animation starts at 78% opacity, leaving room for sampling error. Content below 60% opacity is too faint to
    /// read.
    private static let share = 0.6

    /// The positions of the region's sample points within a frame.
    private let points: [Int]
    private let baseline: [UInt8]
    /// The total stroke contrast once the content settles and the total change from before the action.
    private let ink: Int
    private let change: Int

    /// Takes window coordinates in `positions` in the same order as the frame data. Rejects the sample if the action
    /// makes no discernible difference.
    init(row: CGRect, positions: [CGPoint], baseline: [UInt8], final: [UInt8]) throws {
        let area = CGRect(
            x: row.minX, y: row.minY, width: row.width + Self.travel.width, height: row.height + Self.travel.height)
        points = positions.indices.filter { area.contains(positions[$0]) }
        self.baseline = baseline
        guard !points.isEmpty, baseline.count >= positions.count, final.count >= positions.count
        else { throw Check("arrival region") }
        ink = Self.ink(final, at: points)
        change = Self.difference(final, baseline, at: points)
        // As in the settling check, require at least as much change as 35 points differing by 30 brightness levels
        // each.
        guard min(ink, change) >= 35 * 30 else { throw Check("indistinct arrival") }
    }

    /// Checks that the new content has replaced the old content and its strokes are clear. The old frame, a blank
    /// background, faint content and changes outside the region all fail.
    func isReadable(_ pixels: [UInt8]) -> Bool {
        guard pixels.count >= baseline.count else { return false }
        return Double(Self.difference(pixels, baseline, at: points)) >= Self.share * Double(change)
            && Double(Self.ink(pixels, at: points)) >= Self.share * Double(ink)
    }

    /// Sums the differences in brightness between each point and the region's background, using the median as the
    /// background.
    private static func ink(_ pixels: [UInt8], at points: [Int]) -> Int {
        var counts = [Int](repeating: 0, count: 256)
        for point in points { counts[Int(pixels[point])] += 1 }
        var seen = 0
        let ground = counts.firstIndex { count in
            seen += count
            return seen * 2 >= points.count
        }
        return points.reduce(0) { $0 + abs(Int(pixels[$1]) - (ground ?? 0)) }
    }

    /// Sums the differences between two frames at these points.
    private static func difference(_ one: [UInt8], _ other: [UInt8], at points: [Int]) -> Int {
        points.reduce(0) { $0 + abs(Int(one[$1]) - Int(other[$1])) }
    }

    /// Checks offline counterexamples. The old and new pages have strokes in different positions. The animation starts
    /// with a 24-point offset and 78% opacity.
    static func checkTiming() throws {
        var positions = [CGPoint]()
        for y in stride(from: 8, to: 720, by: 4) {
            for x in stride(from: 12, to: 1268, by: 4) { positions.append(CGPoint(x: x, y: y)) }
        }
        let row = CGRect(x: 700, y: 200, width: 400, height: 120)
        /// Draws a dark stroke every `step` points on a background of brightness 240. The opacity is `strength` and the
        /// offset to the right is `shift`.
        func page(step: Int, strength: Double = 1, shift: Int = 0, inside: Bool = true) -> [UInt8] {
            positions.map { point in
                let drawn = row.offsetBy(dx: CGFloat(shift), dy: 0).contains(point) == inside
                let stroke = drawn && (Int(point.x) - shift) % step < 4 && Int(point.y) % 16 < 8
                return UInt8(240 - (stroke ? 200 * strength : 0))
            }
        }
        let old = page(step: 28)
        let final = page(step: 20)
        let arrival = try Arrival(row: row, positions: positions, baseline: old, final: final)
        let sidebar = zip(old, page(step: 20, inside: false)).map { min($0, $1) }
        for early in [old, sidebar, page(step: 20, strength: 0), page(step: 20, strength: 0.4, shift: 24)] {
            guard !arrival.isReadable(early) else { throw Check("early arrival accepted") }
        }
        for arrived in [page(step: 20, strength: 0.78, shift: 24), page(step: 20, strength: 0.78), final] {
            guard arrival.isReadable(arrived) else { throw Check("arrival missed") }
        }
        // The detail area may start out blank, leaving no old strokes to compare with the new content.
        let opened = try Arrival(row: row, positions: positions, baseline: page(step: 20, strength: 0), final: final)
        guard !opened.isReadable(page(step: 20, strength: 0.4, shift: 24)),
            opened.isReadable(page(step: 20, strength: 0.78, shift: 24))
        else { throw Check("opening arrival") }
        do { _ = try Arrival(row: row, positions: positions, baseline: final, final: final) } catch { return }
        throw Check("unchanged arrival accepted")
    }
}
