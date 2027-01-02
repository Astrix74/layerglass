// Lists the source files for each measurement and rehearsal program. The profile-mac.mjs and rehearse-update.mjs
// scripts compile and run them. The check-mac.mjs script only checks compilation so it can immediately flag programs
// that fall behind app changes.

const benchmarks = "apps/macos/Benchmarks";
const app = "apps/macos/Layerglass";

/** Extra code compiled into Profile when counting objects. */
export const probe = ["-D", "OBSERVATION_PROBE", `${benchmarks}/ObservationProbe.swift`];

/**
 * Source files and compiler options for each program, with paths relative to the repository root. The `core` flag
 * indicates that the program also needs the Rust core and generated Swift interface.
 */
export const meters = {
  /** Drives the app window and times its actions. */
  Profile: {
    core: false,
    options: ["-swift-version", "5"],
    sources: [
      "GuestRoot",
      "Frames",
      "Arrival",
      "Profile",
      "WindowControls",
      "WindowActions",
      "LiveCounts",
      "Clients",
      "ClientFrames",
      "ClientInput",
      "Accessibility",
      "Scrolling",
    ].map((name) => `${benchmarks}/${name}.swift`),
  },
  /** A native window with the same structure for comparison. */
  Control: {
    core: false,
    options: ["-swift-version", "5", "-parse-as-library"],
    sources: [`${benchmarks}/Control.swift`],
  },
  /**
   * Clicks buttons on the user's behalf during the update rehearsal without measuring time. The rehearse-update.mjs
   * script compiles it.
   */
  UpdateDriver: {
    core: false,
    options: ["-swift-version", "5", "-parse-as-library"],
    sources: [`${benchmarks}/GuestRoot.swift`, `${benchmarks}/UpdateDriver.swift`],
  },
  /**
   * Measures the time from a change on disk until the probe retrieves the window report. Uses the app's own index and
   * strings, so it shares the app's module name.
   */
  Publication: {
    core: true,
    options: ["-swift-version", "6", "-module-name", "Layerglass"],
    sources: [
      `${app}/Core/MountedVolumes.swift`,
      `${app}/Core/ToolIdentity.swift`,
      `${app}/Core/LanguageText.swift`,
      `${app}/Core/Catalog.swift`,
      `${app}/Config/AllFiles/FileTree.swift`,
      `${app}/Config/ReportIndex.swift`,
      `${benchmarks}/GuestRoot.swift`,
      `${benchmarks}/Publication.swift`,
    ],
  },
};
