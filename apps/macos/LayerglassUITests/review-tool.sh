#!/bin/sh
# Stands in for Claude Code in UI tests. The test runner is sandboxed and macOS doesn't let it
# execute a script it wrote, so this file, which ships with the tests, passes that script to sh.
exec /bin/sh "$HOME/.review-tool" "$@"
