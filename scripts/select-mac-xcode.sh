#!/bin/bash
# Selects Xcode on a hosted runner by its actual version, so format checks, Swift builds and the
# Rust bridge share one developer directory.
set -euo pipefail

available=()
for app in "$@"; do
  developer="$app/Contents/Developer"
  [[ -d "$developer" ]] || continue
  if ! version=$(DEVELOPER_DIR="$developer" xcodebuild -version 2>&1); then
    available+=("$app (version unknown)")
    continue
  fi
  first=${version%%$'\n'*}
  if [[ "$first" =~ ^Xcode\ 26\.6(\.[0-9]+)?$ ]]; then
    echo "$version"
    echo "DEVELOPER_DIR=$developer" >> "$GITHUB_ENV"
    exit 0
  fi
  available+=("$first")
done

echo "::error::Image ${ImageOS:-macOS} ${ImageVersion:-} ($RUNNER_ARCH) has no usable Xcode 26.6. Available: ${available[*]:-none}." >&2
exit 1
