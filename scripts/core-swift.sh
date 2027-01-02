#!/usr/bin/env bash
# Builds the app interface (crates/layerglass-app) as a static library for the macOS app, then
# generates the Swift code that calls it. Xcode runs this before it compiles the app. You can also
# run it yourself:
#
#   scripts/core-swift.sh [debug|release] [build folder] [Swift folder]
#
# debug builds only for the architecture of this Mac and is fast enough for development. release
# builds for Apple silicon and Intel and joins the two with lipo. The folders default to
# apps/macos/Build and apps/macos/Build/Generated, and neither is in Git. Xcode decides which files
# are in its source folders before a build starts, so the generated Swift files have a folder of
# their own and are listed one by one in the Xcode project.
#
#   <build folder>/lib/liblayerglass_app.a   The static library that Xcode links
#   <build folder>/include/                  C headers and module.modulemap, which let Swift call Rust
#   <Swift folder>/layerglass_app.swift      The app interface
#   <Swift folder>/layerglass_core.swift     Report types
#   <Swift folder>/layerglass_review.swift   Types of the Improve module
#
# UniFFI (crates/uniffi-bindgen) generates Swift bindings from the static library's interface
# metadata so they match the build.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# The Rust library and the app support the same oldest version of macOS.
export MACOSX_DEPLOYMENT_TARGET=26.0

# In the Xcode build phase, look for rustup on the caller's PATH and in its default location,
# because an Xcode opened from Finder has a short PATH. rustup then finds the Cargo and rustc that
# rust-toolchain.toml asks for. The build gets only the variables it needs.
if [[ "${1:-}" == --xcode ]]; then
  cargo_home="${CARGO_HOME:-$HOME/.cargo}"
  rustup="$(PATH="$PATH:$cargo_home/bin" command -v rustup)" || {
    echo "Xcode could not find rustup. Install the Rust toolchain described in CONTRIBUTING.md." >&2
    exit 1
  }
  system_path=/usr/bin:/bin:/usr/sbin:/sbin
  clean=(/usr/bin/env -i HOME="$HOME" CARGO_HOME="$cargo_home" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}")
  if [[ -n "${DEVELOPER_DIR:-}" ]]; then clean+=(DEVELOPER_DIR="$DEVELOPER_DIR"); fi
  cargo="$("${clean[@]}" PATH="$system_path" "$rustup" which cargo)"
  profile=debug
  if [[ "$2" == Release ]]; then profile=release; fi
  exec "${clean[@]}" PATH="${cargo%/*}:$system_path" /bin/bash "$root/scripts/core-swift.sh" "$profile" "$3" "$4"
fi

profile="${1:-release}"
build="${2:-$root/apps/macos/Build}"
swift="${3:-$root/apps/macos/Build/Generated}"
# Build into a fixed folder and take the library from there. A target directory set in the
# environment or the Cargo configuration could otherwise make Xcode link an old library.
target_dir="$root/target"

# Xcode asks Cargo to check its inputs on every build. Identical output keeps its timestamp, so
# Swift isn't compiled and linked again.
copy_if_changed() {
  if ! cmp -s "$1" "$2"; then
    cp "$1" "$2"
  fi
}

generated="$(mktemp -d)"
trap 'rm -rf "$generated"' EXIT
case "$profile" in
  debug)
    # Name the architecture of this Mac, so a default target in the Cargo configuration can't move
    # the library.
    target="$(rustc --print host-tuple)"
    cargo build --locked -p layerglass-app --target "$target" --target-dir "$target_dir"
    library="$target_dir/$target/debug/liblayerglass_app.a"
    mkdir -p "$build/lib"
    copy_if_changed "$library" "$build/lib/liblayerglass_app.a"
    ;;
  release)
    # Build once for each kind of Mac and join the results. The interface is the same in both, so
    # the generator reads only one.
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
      cargo build --locked -p layerglass-app --release --target "$target" --target-dir "$target_dir"
    done
    library="$target_dir/aarch64-apple-darwin/release/liblayerglass_app.a"
    mkdir -p "$build/lib"
    lipo -create -output "$generated/liblayerglass_app.a" \
      "$target_dir/aarch64-apple-darwin/release/liblayerglass_app.a" \
      "$target_dir/x86_64-apple-darwin/release/liblayerglass_app.a"
    copy_if_changed "$generated/liblayerglass_app.a" "$build/lib/liblayerglass_app.a"
    ;;
  *)
    echo "usage: scripts/core-swift.sh [debug|release] [build folder] [Swift folder]" >&2
    exit 2
    ;;
esac

# Read the library from this build, so the bindings match it.
cargo run --locked -q -p uniffi-bindgen --target-dir "$target_dir" -- generate --library "$library" --language swift --out-dir "$generated"

mkdir -p "$build/include" "$swift"
for header in "$generated"/*.h; do
  copy_if_changed "$header" "$build/include/${header##*/}"
done
# Join the module maps in the temporary folder first, so nothing sees an empty file in between.
cat "$generated"/*.modulemap > "$generated/combined.map"
copy_if_changed "$generated/combined.map" "$build/include/module.modulemap"
for source in "$generated"/*.swift; do
  copy_if_changed "$source" "$swift/${source##*/}"
done

echo "Built $profile: $build/lib/liblayerglass_app.a, headers in $build/include, Swift code in $swift"
