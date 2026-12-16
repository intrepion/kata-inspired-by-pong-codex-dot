#!/usr/bin/env bash
# No app instrumentation, signing, release artifacts or deployed content.
set -euo pipefail
: "${GITHUB_ACTIONS:?Hosted runs only}" "${RUNNER_TEMP:?}" "${GITHUB_SHA:?}"
[[ "$GITHUB_ACTIONS" == true && "$(uname -s)" == Darwin ]]
root=$(git rev-parse --show-toplevel)
[[ "$(git -C "$root" rev-parse HEAD)" == "$GITHUB_SHA" ]]
tools=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
scratch=$(mktemp -d "$RUNNER_TEMP/pong-ios-release-smoke.XXXXXXXX")
git -C "$root" archive "$GITHUB_SHA" experiments/native-swift | tar -xf - -C "$scratch"
cp "$tools/PongReleaseSmokeUITest.swift" "$scratch/experiments/native-swift/UITests/"
cd "$scratch/experiments/native-swift"
cat >> project.yml <<'YAML'

schemes:
  PongNativeSwiftReleaseSmoke:
    build:
      targets:
        PongNativeSwift: all
        PongUITests: [test]
    test:
      config: Release
      targets:
        - name: PongUITests
          parallelizable: false
YAML
"$RUNNER_TEMP/xcodegen-2.46.0/xcodegen/bin/xcodegen" generate
device=$(xcrun simctl list devices available -j | python3 "$root/tests/coverage-native-swift/report-ios.py" simulator)
xcrun simctl bootstatus "$device" -b
printf 'Swift uninstrumented Release smoke source: %s\n' "$GITHUB_SHA"
xcodebuild -project PongNativeSwift.xcodeproj -scheme PongNativeSwiftReleaseSmoke \
  -destination "platform=iOS Simulator,id=$device" -configuration Release \
  -parallel-testing-enabled NO -only-testing:PongUITests/PongReleaseSmokeUITest \
  -derivedDataPath "$scratch/derived" -resultBundlePath "$scratch/release-ui.xcresult" \
  CODE_SIGNING_ALLOWED=NO ENABLE_DEBUG_DYLIB=NO test
