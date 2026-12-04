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

# Run the existing red/green scroll fixture through the installed app and UIKit touch events.
fixture=crates/forma/tests/fixtures/svet-scroll-viewport
container=$(xcrun simctl get_app_container "$udid" dev.forma.app data)
mkdir -p "$container/Documents/scroll"
cp "$fixture"/{App,Red.component,Green.component}.ui "$container/Documents/scroll/"
launch_scroll() {
  xcrun simctl launch --terminate-running-process "$udid" dev.forma.app --platform ios --backend svet "$container/Documents/scroll"
  sleep 2
}
launch_scroll
capture scroll-before
axe drag --start-x 48 --start-y 86 --end-x 48 --end-y 64 --udid "$udid"
sleep 1
capture scroll-single
sample=10x6+52+90
[[ "$(region scroll-before "$sample")" != "$(region scroll-single "$sample")" ]]
launch_scroll
capture scroll-reset
[[ "$(region scroll-before "$sample")" == "$(region scroll-reset "$sample")" ]]
"${FORMA_SIMULATOR_FINGERS:?expected the path to Baguette}" fingers --udid "$udid" \
  --from 48,86 --from 72,86 --to 48,64 --to 72,64 --width 393 --height 852 --duration 0.6
sleep 1
capture scroll-double
[[ "$(region scroll-single "$sample")" == "$(region scroll-double "$sample")" ]]
