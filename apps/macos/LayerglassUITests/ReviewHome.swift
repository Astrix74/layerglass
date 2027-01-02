import Foundation
import XCTest

@MainActor
enum ReviewHome {
    static let title = "Include the coupon in checkout tests"
    static let coupon = "Add a coupon code to the checkout page"
    static let project = "work/app/CLAUDE.md"
    static let global = ".claude/CLAUDE.md"
    static let change = "Always test an empty coupon."
    static let globalChange = "Test every checkout."
    static let firstDraft = "Test an empty coupon only in this project."
    static let secondDraft = "Check that the missing coupon leaves the total unchanged."
    /// The user raises the same issue again after the change is applied.
    static let reminder = "You forgot the empty coupon again"

    static func app(for test: XCTestCase, mode: String, language: String) throws -> XCUIApplication {
        let app = try SessionHome.app(for: test, language: language)
        let target = ".local/share/claude/versions/2.1.3"
        try TestEnvironment.write(script, to: ".review-tool", for: app)
        try TestEnvironment.link(target, toResource: "review-tool.sh", of: test, for: app)
        try TestEnvironment.link(".local/bin/claude", to: target, for: app)
        try setMode(mode, in: app)
        return app
    }

    static func setMode(_ mode: String, in app: XCUIApplication) throws {
        try TestEnvironment.write(mode, to: ".review-mode", for: app)
    }

    /// The number of times the review tool has started.
    static func starts(in app: XCUIApplication) -> Int {
        (try? contents(".review-starts", in: app))?.split(separator: "\n").count ?? 0
    }

    static func contents(_ path: String, in app: XCUIApplication) throws -> String {
        try String(contentsOf: TestEnvironment.home(of: app).appendingPathComponent(path), encoding: .utf8)
    }

    private static let script = #"""
        #!/bin/sh
        set -eu
        prompt=$(/bin/cat)
        mode=$(/bin/cat "$HOME/.review-mode")
        case "$prompt" in
            "[Layerglass task]"*) ;;
            *) exit 31 ;;
        esac
        echo started >> "$HOME/.review-starts"
        for arg in "$@"; do
            if [ "$arg" = "--json-schema" ]; then
                case "$mode" in
                    slow) /bin/sleep 45 ;;
                    drafting) /bin/sleep 4 ;;
                    signed-out)
                        echo '{"type":"result","subtype":"error","api_error_status":401,"is_error":true,"result":"Sign in required"}'
                        exit 1 ;;
                    explanation)
                        printf '{"type":"result","subtype":"success","structured_output":{"reply":"%sThe order total stays the same.","suggestion":null}}\n' '\#(String(repeating: "Check the coupon code against the order subtotal.\\n\\n", count: 25))'
                        exit 0 ;;
                    empty)
                        case "$prompt" in
                            *"Discuss one pending suggestion"*)
                                echo '{"type":"result","subtype":"success","structured_output":{"reply":"No suitable revision for this scope. Your previous draft was kept.","suggestion":null}}'
                                exit 0 ;;
                        esac
                        echo '{"type":"result","subtype":"success","structured_output":{"suggestions":[]}}'
                        exit 0 ;;
                esac
                case "$prompt" in
                    *"Discuss one pending suggestion"*)
                        case "$prompt" in
                            *'"target":"project"'*) ;;
                            *) exit 35 ;;
                        esac
                        proposal='\#(firstDraft)'
                        case "$prompt" in
                            *"total unchanged"*) proposal='\#(secondDraft)' ;;
                        esac
                        printf '{"type":"result","subtype":"success","structured_output":{"reply":"Updated","suggestion":{"title":"\#(title)","cause":"no_rule","why":"Only this checkout accepts a coupon.","unverified":null,"evidence":[1],"same_as":null,"reach":"project","project_files":[{"path":"CLAUDE.md","change":"%s"}],"global_files":[]}}}\n' "$proposal"
                        exit 0 ;;
                esac
                case "$mode:$prompt" in
                    many:*"[5] "*) evidence='[1,2,3,4,5]' ;;
                    again:*"[3] \#(reminder)"*) evidence='[3]' ;;
                    grouped:*"[1] Tidy the notes"*"[3] Also cover the empty code"*) evidence='[1,2,3]' ;;
                    *"[2] Also cover the empty code"*) evidence='[2]' ;;
                    *) exit 32 ;;
                esac
                global='[{"path":"~/.claude/CLAUDE.md","change":"\#(globalChange)"}]'
                extra=''
                if [ "$mode" = "two-files" ]; then extra=',{"path":"CLAUDE.local.md","change":"Use local coupons."}'; fi
                if [ "$mode" = "only-project" ]; then global='[]'; fi
                other=''
                if [ "$mode" = "pair" ]; then
                    other=',{"title":"Document the checkout flow","cause":"no_rule","why":"The coupon flow is undocumented.","unverified":null,"evidence":[1],"same_as":null,"reach":"project","project_files":[{"path":"CLAUDE.md","change":"Document the steps."}],"global_files":[]}'
                fi
                if [ "$mode" = "only-global" ]; then
                    printf '{"type":"result","subtype":"success","structured_output":{"suggestions":[{"title":"\#(title)","cause":"no_rule","why":"Checkout is missing a test.","unverified":null,"evidence":%s,"same_as":null,"reach":"global","project_files":[],"global_files":%s}]}}\n' "$evidence" "$global"
                    exit 0
                fi
                printf '{"type":"result","subtype":"success","structured_output":{"suggestions":[{"title":"\#(title)","cause":"no_rule","why":"Missing from the project instructions.","unverified":"Earlier versions","evidence":%s,"same_as":null,"reach":"project","project_files":[{"path":"CLAUDE.md","change":"\#(change)"}%s],"global_files":%s}%s]}}\n' "$evidence" "$extra" "$global" "$other"
                exit 0
            fi
        done
        case "$prompt" in
            *'"path":"~/.claude/CLAUDE.md"'*) file="$HOME/\#(global)"; change='\#(globalChange)' ;;
            *'"path":"CLAUDE.md"'*"\#(secondDraft)"*|*"\#(secondDraft)"*'"path":"CLAUDE.md"'*) file="$HOME/\#(project)"; change='\#(secondDraft)' ;;
            *'"path":"CLAUDE.md"'*) file="$HOME/\#(project)"; change='\#(change)' ;;
            *) exit 33 ;;
        esac
        [ -f "$file" ] && [ ! -L "$file" ] || exit 34
        case "$mode" in
            two-files) echo "Use local coupons." >> "$HOME/work/app/CLAUDE.local.md" ;;
            slow-change) /bin/sleep 45 ;;
            failed) echo "Could not edit this file" >&2; exit 1 ;;
        esac
        printf '%s\n' "$change" >> "$file"
        printf '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"test","name":"Edit","input":{"file_path":"%s"}}]}}\n' "$file"
        if [ "$mode" = "partial" ]; then echo "Stopped after one file" >&2; exit 1; fi
        echo '{"type":"result","subtype":"success","is_error":false,"result":"Added the coupon rule."}'
        """#
}
