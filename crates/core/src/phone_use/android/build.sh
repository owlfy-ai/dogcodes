#!/bin/sh
# Rebuild the bundled device helpers from the Java sources.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
android="$ANDROID_HOME/platforms/android-36/android.jar"
for name in Video Preview Input; do
  lower=$(echo "$name" | tr '[:upper:]' '[:lower:]')
  mkdir "$tmp/$lower"
  javac --release 8 -g:none -classpath "$android" -d "$tmp/$lower" "$name.java"
  "$ANDROID_HOME/build-tools/36.0.0/d8" --release --min-api 26 --lib "$android" --output "$tmp/$lower" "$tmp/$lower/$name.class"
  cp "$tmp/$lower/classes.dex" "$lower.dex"
done
