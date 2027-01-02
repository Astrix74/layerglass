// Configures a disposable GitHub runner to resemble a Mac in everyday use. The runner defaults to a 1024×768 display
// with Reduce Motion and Reduce Transparency on and Keyboard navigation off. The script switches to 1920×1080, disables
// Reduce Transparency, enables Keyboard navigation, and turns Reduce Motion on or off as requested.
//
//   xcrun swift scripts/mac-display.swift true
import AppKit

/// Finds 1920×1080 in the system's list of display modes and switches to it. Stops if the runner lacks that mode to
/// avoid drawing conclusions from a small screen.
func enlarge() {
    let display = CGMainDisplayID()
    let modes = CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] ?? []
    guard let mode = modes.first(where: { $0.width == 1920 && $0.height == 1080 }) else {
        fatalError("The 1920×1080 display mode is unavailable.")
    }
    var change: CGDisplayConfigRef?
    guard CGBeginDisplayConfiguration(&change) == .success,
        CGConfigureDisplayWithDisplayMode(change, display, mode, nil) == .success,
        CGCompleteDisplayConfiguration(change, .permanently) == .success
    else { fatalError("Can't switch display modes.") }
}

/// Writes a system setting in `domain` for the current user. Programs launched afterward read the new value.
func set(_ name: String, _ value: CFPropertyList, in domain: CFString = "com.apple.universalaccess" as CFString) {
    CFPreferencesSetValue(name as CFString, value, domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)
    guard CFPreferencesSynchronize(domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost) else { fatalError("Can't write \(name).") }
}

guard ProcessInfo.processInfo.environment["GITHUB_ACTIONS"] == "true" else { fatalError("Run this script only on a GitHub runner.") }
enlarge()
set("reduceMotion", (CommandLine.arguments.last == "true") as CFBoolean)
set("reduceTransparency", false as CFBoolean)
set("AppleKeyboardUIMode", 2 as CFNumber, in: kCFPreferencesAnyApplication)
