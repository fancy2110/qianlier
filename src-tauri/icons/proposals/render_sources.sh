#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

render() {
  local svg="$1"
  local size="$2"
  local out="$3"
  "$CHROME" \
    --headless=new \
    --disable-gpu \
    --no-sandbox \
    --default-background-color=00000000 \
    --screenshot="$DIR/$out" \
    --window-size="$size,$size" \
    "file://$DIR/$svg" >/dev/null 2>&1
}

render aesthetic-app.svg 1024 source-desktop.png
render aesthetic-ios.svg 1024 source-ios.png
render android-background.svg 1024 source-android-background.png
render android-foreground.svg 1024 source-android-foreground.png
render tray-template.svg 1024 source-tray.png
render notification-symbol.svg 1024 source-notification.png

echo "Rendered source PNGs in $DIR"
