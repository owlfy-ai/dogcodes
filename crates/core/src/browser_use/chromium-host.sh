set -eu

browser=${DOGCODES_CHROMIUM_PATH:-}
if [ -z "$browser" ]; then
    for candidate in google-chrome google-chrome-stable chromium chromium-browser microsoft-edge         "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"         "/Applications/Chromium.app/Contents/MacOS/Chromium"; do
        if browser=$(command -v "$candidate"); then
            break
        fi
    done
fi
[ -n "$browser" ] && [ -x "$browser" ] || exit 127
# `probe` only reports whether a browser is installed.
[ "${1:-}" != probe ] || exit 0
if [ "${1:-}" = details ]; then
    printf '%s\n' "$browser"
    "$browser" --version
    exit
fi
profile=$(mktemp -d "${TMPDIR:-/tmp}/dogcodes-browser.XXXXXXXX")
trap 'rm -rf -- "$profile"' EXIT
"$browser" --headless --site-per-process --remote-debugging-pipe --no-first-run --no-default-browser-check     --disable-background-networking --disable-extensions --disable-dev-shm-usage     --password-store=basic --use-mock-keychain --user-data-dir="$profile" about:blank     3<&0 4>&1 </dev/null >/dev/null 2>/dev/null
