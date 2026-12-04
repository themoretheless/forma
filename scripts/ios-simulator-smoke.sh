#!/usr/bin/env bash
# Exercise the backend chooser and a button in the signed application on a disposable iPhone.
set -euo pipefail
app=${1:?expected Forma.app}
out=${2:?expected evidence directory}
mkdir -p "$out"
runtime=$(xcrun simctl list runtimes -j | jq -er '[.runtimes[] | select(.isAvailable and (.identifier | contains(".iOS-")))] | last.identifier')
device=$(xcrun simctl list devicetypes -j | jq -er '[.devicetypes[] | select(.name == "iPhone 16 Pro")] | first.identifier')
udid=$(xcrun simctl create FormaSmoke "$device" "$runtime")
trap 'xcrun simctl shutdown "$udid" || true; xcrun simctl delete "$udid"' EXIT
xcrun simctl bootstatus "$udid" -b
xcrun simctl install "$udid" "$app"
xcrun simctl launch "$udid" dev.forma.app --platform ios

# Sample solid button interiors well away from labels, corners and the status bar.
# The simulator screenshot embeds a colour profile, so compare colours within the same frame.
capture() {
  local stage="$1"
  xcrun simctl io "$udid" screenshot "$out/$stage.png"
}
region() {
  magick "$out/$1.png" -resize 393x852! -crop "$2" +repage -depth 8 RGB:- | shasum -a 256 | cut -d' ' -f1
}
for i in {1..30}; do
  capture chooser
  if [[ "$(region chooser 8x8+50+125)" != "$(region chooser 8x8+50+235)" ]]; then break; fi
  sleep 1
done
[[ "$(region chooser 8x8+50+125)" != "$(region chooser 8x8+50+235)" ]]
[[ "$(region chooser 5x5+3+125)" == "$(region chooser 5x5+385+125)" ]]
axe tap -x 60 -y 236 --udid "$udid"
for i in {1..20}; do
  capture demo
  if [[ "$(region chooser 8x8+50+125)" != "$(region demo 8x8+50+125)" ]]; then break; fi
  sleep 1
done
[[ "$(region chooser 8x8+50+125)" != "$(region demo 8x8+50+125)" ]]
axe tap -x 60 -y 126 --udid "$udid"
for i in {1..20}; do
  capture clicked
  if [[ "$(region demo 8x8+50+125)" != "$(region clicked 8x8+50+125)" ]]; then break; fi
  sleep 1
done
sleep 1
capture clicked
[[ "$(region demo 8x8+50+125)" != "$(region clicked 8x8+50+125)" ]]
[[ "$(region demo 8x8+50+235)" == "$(region clicked 8x8+50+235)" ]]
