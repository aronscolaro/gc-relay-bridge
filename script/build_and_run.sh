#!/usr/bin/env bash
set -euo pipefail

MODE="${1:-run}"
APP_NAME="gc-relay-bridge"
BUNDLE_ID="com.gcrelaybridge.desktop"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_BUNDLE="$ROOT_DIR/src-tauri/target/debug/bundle/macos/GC Relay Bridge.app"
APP_BINARY="$APP_BUNDLE/Contents/MacOS/$APP_NAME"

pkill -x "$APP_NAME" >/dev/null 2>&1 || true

cd "$ROOT_DIR"
pnpm tauri build --debug --bundles app

open_app() {
  /usr/bin/open -n "$APP_BUNDLE"
}

case "$MODE" in
  run)
    open_app
    ;;
  --debug|debug)
    lldb -- "$APP_BINARY"
    ;;
  --logs|logs)
    open_app
    /usr/bin/log stream --info --style compact --predicate "process == \"$APP_NAME\""
    ;;
  --telemetry|telemetry)
    open_app
    /usr/bin/log stream --info --style compact --predicate "subsystem == \"$BUNDLE_ID\""
    ;;
  --verify|verify)
    open_app
    for attempt in 1 2 3 4 5 6 7 8 9 10; do
      if pgrep -x "$APP_NAME" >/dev/null; then
        exit 0
      fi
      sleep 1
    done
    echo "O processo $APP_NAME não iniciou." >&2
    exit 1
    ;;
  *)
    echo "uso: $0 [run|--debug|--logs|--telemetry|--verify]" >&2
    exit 2
    ;;
esac
