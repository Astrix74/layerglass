// Swift calls Rust through the generated API to check scanning, source text, search, rules, directory descriptions,
// links, errors, and watcher callbacks. The launch script supplies a temporary HOME and uses the same directory for
// writes. The actual home folder from FileManager serves only to prevent accidental runs. A failed assertion exits the
// process.

import Foundation
import Darwin

/// Reports the reason and exits with a failure status if the condition is false.
func check(_ ok: Bool, _ what: String) {
    if !ok {
        FileHandle.standardError.write(Data("failed: \(what)\n".utf8))
        exit(1)
    }
}

/// The Swift receiver for callbacks from the Rust file watcher thread.
final class Listener: ChangeListener {
    let told = DispatchSemaphore(value: 0)
    func changed() { told.signal() }
}

// Use the temporary home folder specified by the test launcher and check it against the user's home folder reported by
// the system.
checkMountedVolumeReader()
let compareInstructions = CommandLine.arguments.count == 4 && CommandLine.arguments[2] == "--instructions"
let compareSettings = CommandLine.arguments.count == 3 && CommandLine.arguments.last == "--settings"
let compareRefusal = CommandLine.arguments.count == 4 && CommandLine.arguments[2] == "--refused"
check(
    CommandLine.arguments.count == 2 || compareInstructions || compareSettings || compareRefusal,
    "the temporary home folder is given")
let home = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true).resolvingSymlinksInPath()
let realHome = FileManager.default.homeDirectoryForCurrentUser.resolvingSymlinksInPath()
check(home.path != realHome.path, "the home folder is not the real one")
check(ProcessInfo.processInfo.environment["HOME"] == CommandLine.arguments[1], "HOME is the temporary home")
final class LocalVolumes: MountedVolumes {
    func volumes() -> [MountedVolume]? {
        [MountedVolume(path: Data([47]), flags: UInt32(MNT_LOCAL))]
    }
}
let core = try Core(volumes: LocalVolumes(), clients: [:])
let snapshot = try core.scan()
guard let report = snapshot.windowReport() else { exit(1) }
check(report.tools.map(\.id) == supportedTools() && report.tools.count == 7, "registered tools")

// Use a separate temporary home folder for comparison with the native tool. Check effective items through the same
// project query as the window. Print paths and how items were included without printing their contents.
if compareSettings {
    let projects = report.tools.first { $0.id == .codex }?.setups.first?.projects ?? []
    guard let project = projects.first(where: { $0.used && $0.path == "~/repo/app" }) else { exit(1) }
    let page = try snapshot.projectView(tool: .codex, project: project.id, shown: []).configuration
    guard let settings = page.settings, settings.unresolved.isEmpty else { exit(1) }
    var values: [String: [String]] = [:]
    for key in ["model", "model_reasoning_effort", "model_verbosity"] {
        guard let merged = settings.merged.first(where: { $0.key == key }),
              let value = merged.value, let written = value.written,
              let file = report.files.first(where: { $0.id == written.file }) else { exit(1) }
        check(page.files.contains { $0.file == written.file && !$0.idle }, "winning source is active: \(key)")
        values[key] = [value.text, file.path]
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(values))
    exit(0)
}

// Check whether anything on the tool or project page makes Codex reject the entire configuration.
if compareRefusal {
    let diagnostics: [ConfigurationDiagnostic]
    if CommandLine.arguments[3] == "project" {
        let projects = report.tools.first { $0.id == .codex }?.setups.first?.projects ?? []
        guard let project = projects.first(where: { $0.path == "~/repo" }) else { exit(1) }
        diagnostics = try snapshot.projectView(tool: .codex, project: project.id, shown: []).configuration.diagnostics
    } else {
        diagnostics = snapshot.setupView(shown: []).scopes.first { $0.tool == .codex }?.diagnostics ?? []
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(diagnostics.contains { $0.blocksConfiguration }))
    exit(0)
}

if compareInstructions {
    let projects = report.tools.first { $0.id == .claudeCode }?.setups.first?.projects ?? []
    check(projects.count == 1, "one isolated project")
    let view = try snapshot.projectView(tool: .claudeCode, project: projects[0].id, shown: [])
    let page = view.configuration
    guard let kind = page.kinds.first(where: { $0.id == .claudeMd }) else { exit(1) }
    let order = view.facts.order
    check(order.later.count == 1, "only the conditional rule is deferred")
    check(order.now.count + order.later.count + order.idle.count == kind.items.count, "every instruction appears exactly once")
    // A stored `false` and a missing approval record both prevent external imports. The window must
    // distinguish the two cases.
    let expected: MemoryOff?
    switch CommandLine.arguments[3] {
    case "missing": expected = .externalApproval
    case "false": expected = .externalApprovalFalse
    case "true": expected = nil
    default: exit(1)
    }
    check(order.idle.count == (expected == nil ? 0 : 1), "only an unapproved external import is idle")
    for id in order.idle {
        guard let item = kind.items.first(where: { $0.id == id }),
              case .memory(let memory) = item.detail else { exit(1) }
        check(item.name == "external.md" && memory.off == expected, "external import records are distinguishable")
        check(page.files.contains { $0.file == item.file && $0.idle }, "inactive file agrees with instruction state")
    }
    var entries: [String] = []
    for slot in order.now {
        guard let item = kind.items.first(where: { $0.id == slot.item }),
              case .memory(let memory) = item.detail,
              let file = report.files.first(where: { $0.id == item.file }) else { exit(1) }
        check(page.files.contains { $0.file == item.file && !$0.idle }, "file agrees with instruction state")
        entries.append((memory.parent == nil ? "session_start " : "include ") + file.path)
    }
    check(Set(entries).count == entries.count, "no duplicate instructions")
    FileHandle.standardOutput.write(try JSONEncoder().encode(entries.sorted()))
    exit(0)
}
guard let memory = report.files.first(where: { $0.path == "~/.claude/CLAUDE.md" }) else {
    check(false, "CLAUDE.md is in the report")
    exit(1)
}
let view = try snapshot.readFile(id: memory.id, tool: .claudeCode)
check(view.text.contains("Always use rust here."), "the file's text")
let search = FileSearch()
guard let names = search.prepare(snapshot: snapshot, query: readQuery(text: "CLAUDE.md"), near: nil, language: .zh, shown: []),
      let body = search.prepare(snapshot: snapshot, query: readQuery(text: "rust"), near: nil, language: .zh, shown: []) else {
    check(false, "prepare search")
    exit(1)
}
check(names.names().flatMap(\.results).contains { $0.file == memory.id }, "a file found by name")
let page = body.complete()
let hits = page.groups.flatMap(\.results).filter { $0.line != nil }
check(!page.changedFiles && hits.count == 1 && hits[0].file == memory.id && hits[0].line == 3, "a line found in the file")
search.cancel()
check(names.names().isEmpty && body.complete().groups.isEmpty, "cancelled search")
check(snapshot.projectRows(shown: []).isEmpty, "no projects here")
check(kindInfo(tool: .codex, kind: .codexMcp)?.verify?.text.zh.contains("/mcp") == true, "how to verify MCP in Codex")
check(kindInfo(tool: .claudeCode, kind: .subagents)?.name.zh == "子代理", "the kind table")
check(toolName(tool: .claudeCode) == "Claude Code", "a tool's name")
check(settingTopics(tool: .claudeCode).first?.id == "model-and-responses", "the settings topics")
check(settingSentence(tool: .codex, domain: .requirements, written: "allowed_approval_policies") != nil, "a requirement's sentence")
check(hookEvents(tool: .codex).first?.name == "SessionStart", "Codex's hook events, in its docs' order")
check(hookEvents(tool: .codex).allSatisfy { $0.sentence != nil }, "Codex's hook events say when they happen")
check(fieldSentence(tool: .claudeCode, owner: .skill, field: "description") != nil, "a field's sentence")
check(keybindingAction(action: "chat:submit") != nil, "a keybinding action's sentence")
check(isDocsLink(url: "https://code.claude.com/docs/en/settings"), "a docs link")
check(!isDocsLink(url: "https://example.com/"), "not a docs link")
check(
    systemPreferenceKeys() == ["com.openai.codex": ["config_toml_base64", "requirements_toml_base64"]],
    "the fixed system preference keys")
do {
    _ = try snapshot.readFile(id: "nope", tool: nil)
    check(false, "an unknown file id throws")
} catch LayerglassError.UnknownFile(let file) {
    check(file == "nope", "the unknown id comes back")
}

// A disk change should notify the Swift listener, then `update` should identify the changed files.
let listener = Listener()
_ = core.watch(listener: listener)
let claudeMd = home.appendingPathComponent(".claude/CLAUDE.md")
try "# Me\n\nAlways use rust here, and Swift.\n".write(to: claudeMd, atomically: true, encoding: .utf8)
check(listener.told.wait(timeout: .now() + 10) == .success, "the listener is told of the change")
let update = try core.update(shown: [])
check(update.change.named.contains { $0.path == "~/.claude/CLAUDE.md" }, "update names the file")

let settings = home.appendingPathComponent(".claude/settings.json")
try "{\n \"model\": }".write(to: settings, atomically: true, encoding: .utf8)
let broken = try core.scan()
let diagnosis = broken.setupView(shown: []).scopes.first { $0.tool == .claudeCode }?.diagnostics.first
check(diagnosis?.kind == .settings && diagnosis?.state == .problem, "Swift receives the confirmed configuration problem")
check(diagnosis?.source.lines?.from == 2, "Swift receives the original location")
try "{}".write(to: settings, atomically: true, encoding: .utf8)
let fixed = try core.scan().setupView(shown: []).scopes.first { $0.tool == .claudeCode }
check(fixed?.diagnostics.isEmpty == true, "a repaired file clears its diagnosis")

// Create administrator sources only under the debug bridge's temporary system root. Release builds ignore this
// variable.
let system = home.deletingLastPathComponent().appendingPathComponent("system", isDirectory: true)
check(URL(fileURLWithPath: ProcessInfo.processInfo.environment["LAYERGLASS_TEST_SYSTEM_ROOT"] ?? "")
    .resolvingSymlinksInPath().path == system.path && system.path != "/", "isolated system root")
let managed = system.appendingPathComponent("Library/Application Support/ClaudeCode/managed-settings.json")
try FileManager.default.createDirectory(at: managed.deletingLastPathComponent(), withIntermediateDirectories: true)
let repository = home.appendingPathComponent("sample", isDirectory: true)
try FileManager.default.createDirectory(at: repository, withIntermediateDirectories: true)
let projectRecord = ["projects": [repository.path: ["hasTrustDialogAccepted": true]]]
try JSONSerialization.data(withJSONObject: projectRecord).write(to: home.appendingPathComponent(".claude.json"))
func managedView() throws -> ProjectConfiguration {
    let current = try core.scan()
    let projects = current.windowReport()?.tools.first { $0.id == .claudeCode }?.setups.first?.projects
    guard let selected = projects?.first(where: { $0.path == "~/sample" }) else { exit(1) }
    return try current.projectView(tool: .claudeCode, project: selected.id, shown: []).configuration
}
try #"{"disableAllHooks":"true","allowManagedHooksOnly":"invalid"}"#.write(to: managed, atomically: true, encoding: .utf8)
let original = try managedView()
let excluded = original.settings?.notCounted.filter { $0.reason == .managedBoolean }
check(excluded?.count == 1 && original.settings?.merged.contains { $0.key == "disableAllHooks" } == false,
      "the quoted disableAllHooks boolean is excluded with a reason")
check(original.settings?.merged.contains { $0.key == "allowManagedHooksOnly" && $0.value?.text == "true" } == true,
      "invalid allowManagedHooksOnly fails closed")
try #"{"disableAllHooks":true,"allowManagedHooksOnly":false}"#.write(to: managed, atomically: true, encoding: .utf8)
let repaired = try managedView().settings
check(repaired?.notCounted.isEmpty == true && repaired?.merged.contains { $0.key == "disableAllHooks" && $0.value?.text == "true" } == true,
      "repaired administrator values count in the same project")

// Check how administrator policy changes affect the same skill. Write only to the isolated system root and temporary
// home folder verified above.
let skillFile = home.appendingPathComponent(".claude/skills/hooked/SKILL.md")
try FileManager.default.createDirectory(at: skillFile.deletingLastPathComponent(), withIntermediateDirectories: true)
try """
    ---
    name: hooked
    description: A skill with hooks
    allowed-tools: Read
    hooks: {Stop: []}
    ---
    The original body remains readable.
    """.write(to: skillFile, atomically: true, encoding: .utf8)
func managedSkill(_ policy: String) throws -> Skill {
    try policy.write(to: managed, atomically: true, encoding: .utf8)
    let current = try core.scan()
    let setup = current.windowReport()?.tools.first { $0.id == .claudeCode }?.setups.first
    guard let item = setup?.kinds.first(where: { $0.id == .skills })?.items.first(where: { $0.name == "hooked" }),
          case .skill(let skill) = item.detail else { exit(1) }
    let body = try current.readFile(id: item.file, tool: .claudeCode)
    check(body.text.contains("The original body remains readable."), "policy preserves the original source")
    return skill
}
let restricted = try managedSkill(#"{"strictPluginOnlyCustomization":["hooks"]}"#)
check(!restricted.blockedByPolicy, "blocking hooks does not block the whole skill")
for name in ["hooks", "allowed-tools"] {
    check(restricted.fields.first { $0.name == name }?.ignored == .pluginOnly, "ignored skill field: \(name)")
}
let blocked = try managedSkill(#"{"strictPluginOnlyCustomization":["skills"]}"#)
check(blocked.blockedByPolicy, "a changed policy now blocks the skill")
let restored = try managedSkill("{}")
check(!restored.blockedByPolicy && restored.fields.allSatisfy { $0.ignored == nil }, "removing policy restores the skill")

print("Swift called the core: \(report.files.count) files read")
