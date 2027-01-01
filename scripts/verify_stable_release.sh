#!/usr/bin/env bash
# Verify that a public stable finalsight executable or macOS bundle excludes -dev, debug,
# and experimental developer cues or identities.
set -euo pipefail

TARGET="${1:-target/release/finalsight}"

if [[ "$TARGET" == *.app ]]; then
    APP_DIR="$TARGET"
    BIN="$APP_DIR/Contents/MacOS/finalsight"
    if [[ ! -x "$BIN" ]]; then
        echo "Stable verification failed: missing executable at $BIN" >&2
        exit 1
    fi
    BUNDLE_ID=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP_DIR/Contents/Info.plist" 2>/dev/null || true)
    BUNDLE_NAME=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleName' "$APP_DIR/Contents/Info.plist" 2>/dev/null || true)
    case "$BUNDLE_ID:$BUNDLE_NAME" in
        *dev*|*Dev*|*experimental*|*Experimental*)
            echo "Stable verification rejected non-public bundle identity: $BUNDLE_NAME ($BUNDLE_ID)" >&2
            exit 1
            ;;
    esac
else
    BIN="$TARGET"
    if [[ ! -x "$BIN" ]]; then
        echo "Stable verification failed: missing executable at $BIN" >&2
        exit 1
    fi
fi

IDENTITY=$("$BIN" --version)
case "$IDENTITY" in
    'finalsight '*-dev*)
        echo "Stable verification rejected dev version: $IDENTITY" >&2
        exit 1
        ;;
    'finalsight '*" (stable)")
        ;;
    *)
        echo "Stable verification rejected $IDENTITY" >&2
        exit 1
        ;;
esac

if ! echo "$IDENTITY" | grep -Eq '^finalsight [0-9]+\.[0-9]+\.[0-9]+ \(stable\)$'; then
    echo "Stable verification rejected unexpected version string: $IDENTITY" >&2
    exit 1
fi

echo "Verified $IDENTITY"
