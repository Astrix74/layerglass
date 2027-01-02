// Checks how an agent's reply splits into blocks.
import Foundation
import Testing

@testable import Layerglass

struct ReplyBlockTests {
    /// Compares only the text, ignoring styles.
    private func plain(_ markdown: String) -> [String] {
        ReplyBlock.parse(markdown).map { block in
            switch block {
            case .text(let text): "text:" + String(text.characters)
            case .heading(let text): "heading:" + String(text.characters)
            case .item(let text, let marker, let depth): "item\(depth)\(marker ?? ""):" + String(text.characters)
            case .quote(let text): "quote:" + String(text.characters)
            case .code(let code): "code:" + code
            case .table(let rows): "table:" + rows.map { $0.map { String($0.characters) }.joined(separator: "|") }.joined(separator: "/")
            case .rule: "rule"
            }
        }
    }

    @Test func referencesAreNumberedOutsideCodeOnly() {
        let first = #":codex-annotation[index="1" id="comment-1"]"#
        let second = #":codex-annotation[index="2"]"#
        let invalid = #":codex-annotation[index="0"]"#
        let one = String(localized: "Annotation \(1)")
        let two = String(localized: "Annotation \(2)")
        #expect(plain("\(first) and \(second)") == ["text:\(one) and \(two)"])
        #expect(plain("`\(first)` and \(invalid)") == ["text:\(first) and \(invalid)"])
        #expect(plain("```\n\(second)\n```") == ["code:\(second)"])
    }

    @Test func agentMailAndAutomaticTagsNeverRenameAUserMessage() {
        let letter = "──── From: author ────\nGot it"
        let agent = MessageHeading(speaker: .agent, text: letter)
        #expect(agent.content == "Got it" && agent.label.hasSuffix("author"))
        #expect(MessageHeading(speaker: .user, text: letter).content == letter)
        let done = "──── From: structworker_1a2b (worker_done) ────\nSubject: Fixed the title\nMade two changes"
        let finished = MessageHeading(speaker: .agent, text: done)
        #expect(finished.content == "Fixed the title\nMade two changes")
        #expect(finished.label == Speaker.agent.label + " · " + String(localized: "Work finished"))
        let auto = "<system-reminder>\nQuick reminder\n</system-reminder>"
        #expect(MessageHeading(speaker: .automatic, text: auto).content == "Quick reminder")
        #expect(MessageHeading(speaker: .user, text: auto).content == auto)
    }

    @Test func codeKeepsItsLinesAndTheListContinuesAfterIt() {
        #expect(
            plain("1. one\n\n```ts\nlet a = 1\n\n  let b = 2\n```\n\n2. two\n3. three")
                == ["item01.:one", "code:let a = 1\n\n  let b = 2", "item02.:two", "item03.:three"])
    }

    @Test func nestedItemsAndTheirSecondParagraphsKeepTheirPlace() {
        #expect(
            plain("- a\n  - b\n    more\n\n  again\n- [ ] c")
                == ["item0•:a", "item1•:b\nmore", "item0:again", "item0•:[ ] c"])
    }

    @Test func emptyCellsStayInTheirColumns() {
        #expect(plain("| a | b |\n| --- | --- |\n| | x |\n| y | |\n\n| c |\n| --- |\n| z |") == ["table:a|b/|x/y|", "table:c/z"])
        #expect(plain("| a | b |\n| --- | --- |\n| | |\n| x | y |") == ["table:a|b/|/x|y"])
    }

    @Test func aTableWithTooManyCellsIsShownAsLinesOfText() {
        let row = "|" + String(repeating: " |", count: 100)
        let header = "| a | b |" + String(repeating: " c |", count: 98)
        let rule = "|" + String(repeating: " --- |", count: 100)
        let text = ([header, rule] + Array(repeating: row, count: 60) + ["| x | y |" + String(repeating: " |", count: 98)])
            .joined(separator: "\n")
        let blocks = plain(text)
        #expect(blocks.count == 1 && blocks[0].hasPrefix("code:a | b | c") && blocks[0].hasSuffix("\nx | y"))
    }

    @Test func emptyCellsKeepTheirColumnsOnBothSidesOfTheLimit() {
        let header = "| id | cost | tax |\n| --- | --- | --- |\n"
        let end = "| B | | 17 |\n| C | 17 | |\n| 1 \\| 2 | | 5 |"
        let small = plain(header + String(repeating: "| A | 1 | 2 |\n", count: 1_329) + end)
        #expect(small.count == 1 && small[0].hasPrefix("table:id|cost|tax/A|1|2/") && small[0].hasSuffix("/B||17/C|17|/1 | 2||5"))
        let large = plain(header + String(repeating: "| A | 1 | 2 |\n", count: 1_330) + end)
        #expect(large.count == 1 && large[0].hasPrefix("code:id | cost | tax\nA | 1 | 2\n"))
        #expect(large[0].hasSuffix("\nB |  | 17\nC | 17\n1 \\| 2 |  | 5"))
    }

    @Test func aCancelledParseStopsEarly() async {
        let text = String(repeating: "paragraph\n\n", count: 2_000)
        let blocks = await Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return ReplyBlock.parse(text).count
        }.value
        #expect(blocks == 0)
    }

    @Test func headingsQuotesTagsAndLineBreaksSurvive() {
        #expect(
            plain("# T\nfirst\nsecond <b>\n\n> said\n> twice\n\n---\n<note>\nraw\n</note>")
                == ["heading:T", "text:first\nsecond <b>", "quote:said\ntwice", "rule", "text:<note>\nraw\n</note>"])
        #expect(plain("") == [])
    }

    @Test func aLongReplyIsParsedInPartsWithoutBreakingCodeOrLists() {
        let filler = String(repeating: "word ", count: 14_000)
        let text = "\(filler)\n\n```\na\n\nb\n```\n\n1. one\n\n   more\n\n\(filler)\n\n# End\n\n```\n\(filler)\n\nlast\n```"
        let blocks = plain(text)
        #expect(blocks[1] == "code:a\n\nb" && blocks[2] == "item01.:one" && blocks[3] == "item0:more")
        #expect(blocks[5] == "heading:End" && blocks.last?.hasSuffix("\n\nlast") == true && blocks.count == 7)
    }

    @Test func aLinkDefinedInAnotherPartOfALongReplyKeepsItsAddress() {
        let text = "[text][test]\n\n" + String(repeating: "paragraph\n\n", count: 7_000)
        let blocks = plain(text + "[note]: plain words\n\n[test]: https://example.test")
        #expect(blocks.first == "text:text (https://example.test)")
        #expect(blocks.last == "text:[note]: plain words" && blocks.count == 7_002)
    }

    @Test func aLongReplyShowsTheSameWordsAsAShortOne() {
        let filler = String(repeating: "word ", count: 14_000).trimmingCharacters(in: .whitespaces)
        for end in [
            "[test]: https://example.test/a)", "[ ]: thing", "[test]:\n  https://example.test", "    [test]: https://example.test",
            "~~~\ncode\n~~~  \n[test]: https://example.test", "[a]:\n  https://a.test\n[test]: https://example.test",
            "# Header\n[test]: https://example.test", "> [test]: https://example.test",
            (0..<3_000).map { "[a\($0)]: https://example.test/\($0)" }.joined(separator: "\n") + "\n[test]: https://example.test",
        ] {
            let short = plain("[text][test]\n\nword\n\n" + end)
            let long = plain("[text][test]\n\n\(filler)\n\n" + end)
            #expect(long.map { $0 == "text:" + filler ? "text:word" : $0 } == short, "\(end)")
        }
    }

    @Test func webAddressesAreShownButCannotBeOpened() {
        #expect(plain("a [test](HTTPS://example.test) b") == ["text:a test (HTTPS://example.test) b"])
        let blocks = ReplyBlock.parse("**See** [pull request](https://example.test/1), https://example.test and [a.ts](src/a.ts)")
        guard case .text(let text) = blocks.first else { return #expect(Bool(false)) }
        #expect(String(text.characters) == "See pull request (https://example.test/1), https://example.test and a.ts")
        #expect(text.runs.allSatisfy { $0.link == nil })
        #expect(text.runs.contains { $0.inlinePresentationIntent == .stronglyEmphasized })
    }
}
