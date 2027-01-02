// Splits long, masked, syntax-highlighted file text into sections the user can jump to directly. TextKit receives only
// the current section so layout stays responsive even for a JSON file on a single line.
import AppKit

/// Sections of the same text share the original character positions, line numbers, and marks. Section boundaries favor
/// line breaks.
struct FileTextSections: Sendable {
    /// The full text the user can see and copy in this version.
    let whole: FileTextContent
    /// Each section's UTF-16 range in the full attributed string, calculated in the background.
    let ranges: [NSRange]

    /// Splits text at grapheme cluster boundaries so joining the sections reproduces the user's original text.
    init(_ whole: FileTextContent, limit: Int = Layout.fileLayoutBatch, threshold: Int = Layout.fileLayoutThreshold) {
        self.whole = whole
        let string = whole.text.string as NSString
        // Limit the size of each layout pass even for a single long line while keeping text and selections continuous
        // for ordinary multiline scripts.
        if string.length <= threshold,
            zip(whole.lineStarts, whole.lineStarts.dropFirst() + [string.length])
                .allSatisfy({ $1 - $0 <= limit })
        {
            ranges = [NSRange(location: 0, length: string.length)]
            return
        }
        var sections: [NSRange] = []
        var start = 0
        while string.length - start > limit, !Task.isCancelled {
            let proposed = start + limit
            let startOfLine = whole.lineStarts[Self.line(at: proposed, in: whole.lineStarts)]
            // Break very long lines across pages between grapheme clusters so emoji, composed characters, and line
            // breaks stay intact.
            var end = startOfLine > start ? startOfLine : string.rangeOfComposedCharacterSequence(at: proposed - 1).upperBound
            if end < string.length, end > start,
                whole.text.attribute(.link, at: end - 1, effectiveRange: nil) != nil
            {
                var link = NSRange()
                _ = whole.text.attribute(
                    .link, at: end - 1, longestEffectiveRange: &link,
                    in: NSRange(location: start, length: string.length - start))
                if link.location < end && end < link.upperBound {
                    // Keep masked values and clickable references of ordinary length within one section. Very long
                    // links remain clickable on both sides of a break.
                    if link.location > start { end = link.location } else if link.length <= limit { end = link.upperBound }
                }
            }
            sections.append(NSRange(location: start, length: end - start))
            start = end
        }
        sections.append(NSRange(location: start, length: string.length - start))
        ranges = sections
    }

    /// Opens the section containing the start of the target line after a jump to the source. Starts on the first page
    /// if no line was specified.
    func index(for line: UInt32?) -> Int {
        guard let line, line >= whole.firstLine else { return 0 }
        let relative = Int(line - whole.firstLine)
        guard whole.lineStarts.indices.contains(relative) else { return ranges.count - 1 }
        let offset = whole.lineStarts[relative]
        return ranges.firstIndex { $0.upperBound > offset } ?? ranges.count - 1
    }

    /// Returns the section containing the mark at `index`, or `nil` if the mark isn't currently clickable.
    func index(ofMark index: Int) -> Int? {
        let link = FileTextContent.link(toMark: index)
        var found: Int?
        whole.text.enumerateAttribute(.link, in: NSRange(location: 0, length: whole.text.length)) { value, range, stop in
            guard value as? String == link else { return }
            found = ranges.firstIndex { $0.contains(range.location) }
            stop.pointee = true
        }
        return found
    }

    /// Preserves the original line numbers, diagnostics, and clickable text attributes for this section. A trailing
    /// blank line in the original file belongs to the last section.
    func content(at index: Int) -> FileTextContent {
        guard ranges.count > 1 else { return whole }
        let range = ranges[index]
        let first = Self.line(at: range.location, in: whole.lineStarts)
        let lastPosition = index == ranges.count - 1 ? range.upperBound : max(range.location, range.upperBound - 1)
        let last = Self.line(at: lastPosition, in: whole.lineStarts)
        let lower = whole.firstLine + UInt32(first)
        let upper = whole.firstLine + UInt32(last)
        var notes: [UInt32: LineNotes] = [:]
        for number in lower...upper { notes[number] = whole.labels[number] }
        let marked = whole.marked.flatMap { $0.overlaps(lower...upper) ? $0.clamped(to: lower...upper) : nil }
        let starts = whole.lineStarts[first...last].map { max(0, $0 - range.location) }
        return FileTextContent(
            text: whole.text.attributedSubstring(from: range), lineStarts: starts, firstLine: lower,
            labels: notes, marked: marked)
    }

    /// Finds the line containing this UTF-16 offset in the sorted list of line starts.
    private static func line(at offset: Int, in starts: [Int]) -> Int {
        var low = 0
        var high = max(0, starts.count - 1)
        while low < high {
            let middle = (low + high + 1) / 2
            if starts[middle] <= offset { low = middle } else { high = middle - 1 }
        }
        return low
    }
}
