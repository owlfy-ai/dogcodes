#!/bin/sh
set -eu
out="$1/libdogframes.dylib"
xcrun clang -dynamiclib -fobjc-arc -mmacosx-version-min=14.4 -framework AppKit \
  -framework CoreMedia -framework CoreImage -framework ScreenCaptureKit \
  "$(dirname "$0")/window.m" -o "$out" -install_name "$out"
