// Times display frames on an isolated desktop. Subscribes only to this run's synthetic window and compares brightness
// samples frame by frame without saving images or audio. Apple's SCStreamFrameInfo.displayTime uses the same time base
// as the mach_absolute_time reading taken before input.
import AppKit
import CoreMedia
import CoreVideo
import ScreenCaptureKit

/// Measures from just before a mouse or keyboard action until the target content becomes readable and then settles.
/// Rejects samples with no new frames.
final class WindowFrames: NSObject, SCStreamOutput, @unchecked Sendable {
    /// All state access goes through this serial queue. Capture callbacks never wait for the main thread or interact
    /// with the accessibility tree.
    private let queue = DispatchQueue(label: "Layerglass.Benchmark.Frames")
    private var stream: SCStream?
    private var windows = [SCWindow]()
    private var last = [UInt8]()
    private var baseline = [UInt8]()
    private var start: UInt64 = 0
    /// While the accessibility check still can't find the target, placeholder frames before this time can't serve as
    /// the final reference.
    private var missingUntil: UInt64 = 0
    /// Once the accessibility tree confirms the target row, uses the last frame to find the first readable frame in the
    /// history. Releases the samples when the action ends.
    private var history = [(Double, [UInt8])]()
    /// Only typing a search query requires checking strokes pixel by pixel. In the fixed-width fixture, the matching
    /// row's title is on the left of the panel.
    private var sampleTitle = false
    /// In a 1280 × 800 window, the centered 680-point search panel starts at x = 300. The 8-point list margin and 42
    /// points before the title put the first row's title at x = 350. Allows some room on both sides and verifies the
    /// actual bounds through Accessibility. This range and the offline counterexamples below need to stay in sync with
    /// `Layout.searchWidth` and the row padding.
    private static let titleColumns = 322..<418
    /// Allows for variation in the toolbar and list group headings above. Rejects out-of-bounds samples.
    private static let titleRows = 96..<512
    /// Only search commands add these single-channel samples to each frame. The samples are released when the action
    /// ends.
    private static let titleSize = titleColumns.count * titleRows.count
    /// Samples the channel and version in Overview densely only in the second window under test. Sparse samples of
    /// toolbar icon changes can't establish when these short strings change.
    private var clientRegion: CGRect?
    /// Stores version text references for both installations during warmup only.
    private var clientFrames = ClientFrames()
    /// In two-window runs, each window keeps the server name suffix from its own search result. Single-window runs
    /// leave this disabled.
    private var clientTitle = ClientTitle()
    private var clock = mach_timebase_info_data_t()
    /// Coordinates of the points sampled every four pixels in each 1280 × 800 frame, in the same order as `stream`
    /// samples them.
    private static let positions = stride(from: 8, to: 9 * 800 / 10, by: 4).flatMap { y in
        stride(from: 12, to: 1280 - 12, by: 4).map { x in CGPoint(x: x, y: y) }
    }

    /// Requires a single main window on the first call. On the second, identifies the new window by matching the same
    /// process and the system's window coordinates and size. Never falls back to the first window in the list.
    func attach(to pid: pid_t, matching frame: CGRect? = nil, clientRow: CGRect? = nil) throws {
        guard CGPreflightScreenCaptureAccess() else { throw Check("missing guest screen access") }
        mach_timebase_info(&clock)
        let catalog = DispatchGroup()
        catalog.enter()
        SCShareableContent.getExcludingDesktopWindows(true, onScreenWindowsOnly: true) { list, _ in
            self.queue.async {
                self.windows = list?.windows.filter { $0.owningApplication?.processID == pid && $0.frame.width > 800 } ?? []
                catalog.leave()
            }
        }
        guard catalog.wait(timeout: .now() + 10) == .success else { throw Check("guest window") }
        let windows = queue.sync { self.windows }.filter { window in
            guard let frame else { return true }
            return window.frame.size == frame.size && abs(window.frame.minX - frame.minX) <= 1
                && abs(window.frame.minY - frame.minY) <= 1
        }
        guard windows.count == 1 else { throw Check("expected one test window") }
        if let clientRow { clientRegion = try ClientFrames.region(in: clientRow) }
        let options = SCStreamConfiguration()
        options.width = 1280
        options.height = 800
        options.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        options.queueDepth = 3
        options.showsCursor = false
        options.capturesAudio = false
        options.ignoreShadowsSingleWindow = true
        options.pixelFormat = kCVPixelFormatType_32BGRA
        let source = SCStream(filter: SCContentFilter(desktopIndependentWindow: windows[0]), configuration: options, delegate: nil)
        try source.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        stream = source
        source.startCapture(completionHandler: nil)
        try waitUntil("first frame") { self.queue.sync { !self.last.isEmpty } }
    }

    /// Samples the version region only if it stays stable across two frames. Leaves warmup references untouched once
    /// measurement starts.
    func rememberClient(_ label: String) throws {
        func current() throws -> [UInt8] {
            guard let clientRegion else { throw Check("no client card") }
            let count = Int(clientRegion.width * clientRegion.height)
            guard last.count >= count else { throw Check("incomplete client card") }
            return Array(last.suffix(count))
        }
        let first = try queue.sync { try current() }
        Thread.sleep(forTimeInterval: 0.25)
        try queue.sync { try clientFrames.remember(label, before: first, after: current()) }
    }

    /// The control may report the new version before it appears on screen. Waits until the new text replaces the old
    /// text and stays unchanged for 250 milliseconds. This wait doesn't affect the first display time because `end`
    /// looks it up in frames already captured.
    func settleClient() throws {
        func region(of frame: [UInt8]) throws -> ArraySlice<UInt8> {
            guard let clientRegion else { throw Check("no client card") }
            return frame.suffix(Int(clientRegion.width * clientRegion.height))
        }
        let old = try queue.sync { try region(of: baseline) }
        var seen = old
        var steady = ContinuousClock.now
        try waitUntil("client pixels") {
            guard let next = try? queue.sync(execute: { try region(of: last) }) else { return false }
            if next != seen {
                seen = next
                steady = .now
            }
            let replaced = zip(old, seen).count { abs(Int($0) - Int($1)) >= 30 } >= 70
            return replaced && steady.duration(to: .now) >= .milliseconds(250)
        }
    }

    /// Stops capturing frames before the main window closes.
    func stop() {
        stream?.stopCapture(completionHandler: nil)
        stream = nil
    }

    /// Saves the reference frame before the action. Each action specifies its own target region to check in the frame
    /// history.
    func begin(query: Bool = false) {
        queue.sync {
            sampleTitle = query
            baseline = last
            missingUntil = 0
            start = mach_absolute_time()
        }
    }

    /// Marks the target as unavailable. Once the next check confirms it, reporting a result requires a frame from the
    /// corresponding time interval.
    func missingTarget() {
        let now = mach_absolute_time()
        queue.sync { missingUntil = now }
    }

    /// Waits for the capture pipeline to deliver frames already drawn, then looks up their times on the same serial
    /// queue. The wait doesn't count toward frame times.
    func end(_ label: String, _ index: Int, match: CGRect) throws {
        Thread.sleep(forTimeInterval: 0.1)
        try queue.sync {
            let earliest = missingUntil > start ? Double(missingUntil - start) * Double(clock.numer) / Double(clock.denom) / 1_000_000 : 0
            start = 0
            defer {
                baseline.removeAll()
                history.removeAll()
            }
            guard let end = history.last?.0, end >= earliest else { throw Check("missing frame \(label) \(index)") }
            let readable: Double
            let settled: Double
            let requireTitle = label == "query" || label.hasPrefix("query:")
            guard sampleTitle == requireTitle else { throw Check("query capture mode") }
            do {
                if let clientRegion, !sampleTitle {
                    guard try ClientFrames.region(in: match) == clientRegion else { throw Check("client card moved") }
                    settled = try clientFrames.visibleTime(label, history: history, baseline: baseline, since: earliest)
                    readable = settled
                } else {
                    settled = try resultTime(
                        for: match, since: earliest, requireTitle: requireTitle,
                        clientRound: label.hasPrefix("query:") ? index : nil)
                    // Matching rows and versions require a point-by-point glyph match. For other actions, also find the
                    // first frame where the content is readable.
                    readable = requireTitle ? settled : try readableTime(in: match, since: earliest, before: settled)
                }
            } catch { throw Check("\(label) \(index) \(error)") }
            print("frame", label, index, readable, settled)
            fflush(stdout)
        }
    }

    /// Returns the earliest time the target region is readable, no later than the time it settles.
    private func readableTime(in row: CGRect, since earliest: Double, before settled: Double) throws -> Double {
        guard let final = history.last?.1 else { throw Check("no target frames") }
        let arrival = try Arrival(row: row, positions: Self.positions, baseline: baseline, final: final)
        let readable = history.first { ms, pixels in ms >= earliest && ms < settled && arrival.isReadable(pixels) }
        return readable?.0 ?? settled
    }

    /// Uses the last frame of the first matching row as the reference. Excludes frames that only show typed characters,
    /// focus changes or old results disappearing. Allows small differences in antialiasing.
    private func resultTime(for row: CGRect, since earliest: Double, requireTitle: Bool, clientRound: Int? = nil) throws -> Double {
        guard let final = history.last?.1, final.count == baseline.count + (requireTitle ? Self.titleSize : 0)
        else { throw Check("no target frames") }
        var suffix = [Int]()
        var titlePixels = [Int]()
        var letters = [Int]()
        var gaps = [Int]()
        if requireTitle {
            // The padding and icon before "trial" take up 10 + 22 + 10 points. Check only the name, excluding the
            // subtitle and tool logo.
            let x = Int((row.minX + 42).rounded())
            let y = Int(row.midY.rounded())
            let columns = x..<(x + 28)
            let rows = (y - 8)..<(y + 8)
            // Sample another 26 points only in two-window runs to cover the first distinct strokes of "blue" and
            // "green".
            let suffixWidth = 26
            if clientRound != nil, columns.upperBound + suffixWidth > Self.titleColumns.upperBound {
                throw Check("service suffix bounds")
            }
            guard Self.titleColumns.clamped(to: columns) == columns, Self.titleRows.clamped(to: rows) == rows
            else { throw Check("query bounds") }
            var separated = 0
            for line in rows {
                let offset =
                    baseline.count + (line - Self.titleRows.lowerBound) * Self.titleColumns.count
                    + x - Self.titleColumns.lowerBound
                let strip = offset..<(offset + columns.count)
                if clientRound != nil { suffix.append(contentsOf: strip.upperBound..<(strip.upperBound + suffixWidth)) }
                // The row background flanks the name, but the gaps between letters show the brighter match highlight.
                // Count only white strokes at least 45 brightness levels away from adjacent gaps. The gaps needn't
                // match the outer row background. Both strokes and gaps must match the final frame.
                let ink = max(200, Int(final[strip].min() ?? 255) + 45)
                var hasInk = false
                var hasGap = false
                var strokes = false
                for pos in strip {
                    titlePixels.append(pos)
                    if Int(final[pos]) >= ink {
                        letters.append(pos)
                        if hasGap { strokes = true }
                        hasInk = true
                    } else if Int(final[pos]) <= ink - 45 {
                        gaps.append(pos)
                        if hasInk { hasGap = true }
                    }
                }
                if strokes { separated += 1 }
            }
            // Require distinct strokes on at least two separate scan lines. Solid blocks, patches of white background
            // and the text cursor must all fail.
            guard separated >= 2, letters.count >= 6, gaps.count >= 6 else { throw Check("missing result title") }
            if let clientRound { try clientTitle.verify(final, positions: suffix, warmup: clientRound == 0) }
        }
        guard final.count >= Self.positions.count else { throw Check("capture size") }
        let changed = Self.positions.indices.filter {
            row.contains(Self.positions[$0]) && abs(Int(baseline[$0]) - Int(final[$0])) >= 30
        }
        guard changed.count >= 35 else { throw Check("missing result pixels") }
        // The match highlight can also contrast with the row background. Require separate background samples between
        // glyphs as well.
        for (ms, pixels) in history where ms >= earliest && pixels.count == final.count {
            func matches(_ indices: [Int]) -> Bool {
                let seen = indices.count { abs(Int(pixels[$0]) - Int(final[$0])) < 20 }
                return seen * 100 >= indices.count * 95
            }
            if matches(changed) && matches(titlePixels) && matches(letters) && matches(gaps),
                clientRound == nil || clientTitle.matches(pixels, positions: suffix)
            {
                return ms
            }
        }
        throw Check("no matching frame")
    }

    /// Checks an offline counterexample. The whole row background appears at 50 ms and the white text at 120 ms. Only
    /// the second frame counts as a readable match.
    static func checkSearchTiming() throws {
        try ClientFrames.checkTiming()
        try Arrival.checkTiming()
        let meter = WindowFrames()
        let row = CGRect(x: 308, y: 180, width: 664, height: 42)
        let columns = (1280 - 24) / 4
        let rows = (800 * 9 / 10 - 8) / 4
        meter.baseline = Array(repeating: 245, count: columns * rows)
        let background = Array(repeating: UInt8(100), count: meter.baseline.count)
        meter.history = [(50, background)]
        guard try meter.resultTime(for: row, since: 0, requireTitle: false) == 50 else { throw Check("row timing") }
        let shade = background + Array(repeating: UInt8(100), count: titleSize)
        // Draw separate strokes across the solid match highlight. Sampling at 4-point intervals would miss these
        // strokes, which are only 1 pixel wide.
        var highlight = shade
        var partial = shade
        var text = shade
        for y in 193..<209 {
            for x in 350..<378 {
                let index = background.count + (y - titleRows.lowerBound) * titleColumns.count + x - titleColumns.lowerBound
                highlight[index] = 147
                if x < 374 { partial[index] = 147 }
                // As in the real window, the highlight between letters is 47 levels brighter than the background at the
                // edges. Four pixels retain the row background.
                if x < 374 {
                    text[index] = [353, 359, 365, 373].contains(x) && (197...205).contains(y) ? 255 : 147
                }
            }
        }
        // The names share a prefix but have different suffix glyphs. Accept only the version for this window. Reject
        // clipped names and names from the other window.
        var right = text
        var wrong = text
        for line in 196..<206 {
            let offset = background.count + (line - titleRows.lowerBound) * titleColumns.count - titleColumns.lowerBound
            for column in [379, 386, 394] { right[offset + column] = 255 }
            for column in [382, 388, 396] { wrong[offset + column] = 255 }
        }
        meter.history = [(80, right)]
        _ = try meter.resultTime(for: row, since: 0, requireTitle: true, clientRound: 0)
        meter.history = [(40, text), (80, wrong), (115, right)]
        guard try meter.resultTime(for: row, since: 0, requireTitle: true, clientRound: 1) == 115
        else { throw Check("wrong window accepted") }
        for missing in [text, wrong] {
            meter.history = [(40, missing)]
            do {
                _ = try meter.resultTime(for: row, since: 0, requireTitle: true, clientRound: 1)
            } catch let error as Check where error.description == "unexpected service suffix" { continue }
            throw Check("wrong service accepted")
        }
        let blank = highlight.map { $0 == 147 ? UInt8(245) : $0 }
        let patch = partial.map { $0 == 147 ? UInt8(245) : $0 }
        for missing in [shade, blank, highlight, partial, patch] {
            meter.history = [(50, missing), (120, text)]
            guard try meter.resultTime(for: row, since: 0, requireTitle: true) == 120
            else { throw Check("search title timing") }
            meter.history = [(50, missing)]
            do {
                _ = try meter.resultTime(for: row, since: 0, requireTitle: true)
            } catch let error as Check where error.description == "missing result title" { continue }
            throw Check("missing title accepted")
        }
    }

    /// Samples the green channel every four pixels.
    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard
            let metadata = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?
                .first,
            metadata[.status] as? Int == SCFrameStatus.complete.rawValue,
            let time = (metadata[.displayTime] as? NSNumber)?.uint64Value,
            let buffer = sample.imageBuffer
        else { return }
        let w = CVPixelBufferGetWidth(buffer)
        let h = CVPixelBufferGetHeight(buffer)
        let pitch = CVPixelBufferGetBytesPerRow(buffer)
        guard CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess else { return }
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let bytes = CVPixelBufferGetBaseAddress(buffer)?.assumingMemoryBound(to: UInt8.self) else { return }
        let measuring = start > 0 && time >= start
        var pixels = [UInt8]()
        pixels.reserveCapacity(w * h / 16)
        for y in stride(from: 8, to: 9 * h / 10, by: 4) {
            for x in stride(from: 12, to: w - 12, by: 4) {
                pixels.append(bytes[y * pitch + x * 4 + 1])
            }
        }
        // Sample the same small region even while idle to compare the actual version text before and after switching.
        // Default single-window measurements keep the original sample points and thresholds.
        if let area = clientRegion {
            guard area.maxX <= CGFloat(w), area.maxY <= CGFloat(h) else { return }
            for y in Int(area.minY)..<Int(area.maxY) {
                let row = bytes + y * pitch
                for x in Int(area.minX)..<Int(area.maxX) { pixels.append(row[x * 4 + 1]) }
            }
        }
        last = pixels
        guard measuring, pixels.count == baseline.count else { return }
        let ms = Double(time - start) * Double(clock.numer) / Double(clock.denom) / 1_000_000
        if sampleTitle {
            guard w >= Self.titleColumns.upperBound, h >= Self.titleRows.upperBound else { return }
            pixels.reserveCapacity(pixels.count + Self.titleSize)
            for y in Self.titleRows {
                let row = bytes + y * pitch
                for x in Self.titleColumns { pixels.append(row[x * 4 + 1]) }
            }
        }
        history.append((ms, pixels))
    }
}
