// Overview shows which account the tool is signed in to. If the account isn't available, Overview explains why and
// never presents an old file as evidence of a current login.
import XCTest

final class OverviewAccountTests: XCTestCase {
    /// The email address, plan, and source file are visible without expanding anything. The account ID stays hidden.
    /// The account and any independently selected provider appear separately.
    @MainActor
    func testTheAccountAndPlanAreShownWithoutExpandingAnything() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            #"{"env":{"ANTHROPIC_BASE_URL":"https://gateway.example.test/v1"}}"#,
            to: ".claude/settings.json", for: app)
        try TestEnvironment.write(
            #"{"oauthAccount":{"accountUuid":"synthetic-account","emailAddress":"me@example.test","organizationType":"claude_pro"}}"#,
            to: ".claude.json", for: app)
        app.launch()

        XCTAssertTrue(app.buttons["overview:claudeCode"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.showing("me@example.test").waitForExistence(timeout: 20))
        XCTAssertTrue(app.showing("Claude Pro").exists)
        XCTAssertTrue(app.showing("From ~/.claude.json").exists)
        XCTAssertTrue(app.showing("gateway.example.test").exists)
        try app.requireMask("synthetic-account")
        keepScreenshot(app, "account-local")
    }

    /// When the credential store takes precedence, the sign-in method in an old file mustn't be labeled as the current
    /// account. The app doesn't infer accounts for other tools.
    @MainActor
    func testCredentialStoreAndUnverifiedToolShowDifferentEvidence() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("{}", to: ".claude/settings.json", for: app)
        try TestEnvironment.write(
            "cli_auth_credentials_store = 'keyring'\nopenai_base_url = 'https://'", to: ".codex/config.toml", for: app)
        try TestEnvironment.write(#"{"auth_mode":"chatgpt"}"#, to: ".codex/auth.json", for: app)
        try TestEnvironment.write("{}", to: ".openclaw/openclaw.json", for: app)
        app.launch()

        app.selectTool("Codex")
        XCTAssertTrue(app.buttons["overview:codex"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.showing("Provider unknown").waitForExistence(timeout: 20))
        XCTAssertTrue(app.showing("Account is in Keychain").waitForExistence(timeout: 20))
        XCTAssertFalse(app.showing("From ~/.codex/auth.json").exists)
        keepScreenshot(app, "account-store")
        app.selectTool("OpenClaw")
        XCTAssertTrue(app.showing("Check your sign-in status in OpenClaw.").waitForExistence(timeout: 20))
        XCTAssertFalse(app.showing("Account is in Keychain").exists)
    }
}
