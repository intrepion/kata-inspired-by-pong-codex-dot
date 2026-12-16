#!/usr/bin/env bash
# Draft hosted-only diagnostic: run an instrumented copy, not the original app.
set -euo pipefail
: "${GITHUB_ACTIONS:?Hosted runs only}" "${RUNNER_TEMP:?}" "${GITHUB_SHA:?}"
[[ "$GITHUB_ACTIONS" == true && "$(uname -s)" == Darwin ]]
root=$(git rev-parse --show-toplevel)
[[ "$(git -C "$root" rev-parse HEAD)" == "$GITHUB_SHA" ]]
test -z "$(git -C "$root" status --porcelain --untracked-files=no)"
tools=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
scratch=$(mktemp -d "$RUNNER_TEMP/pong-app-branch.XXXXXXXX")
git -C "$root" archive "$GITHUB_SHA" experiments/native-swift | tar -xf - -C "$scratch"
cp "$tools/probe-app.py" "$scratch/probe-app.py"
python3 "$scratch/probe-app.py"
cp "$tools/PongReportOnlyProbe.swift" "$scratch/experiments/native-swift/App/PongReportOnlyProbe.swift"
python3 "$tools/stage-fault-inputs.py" "$scratch/experiments/native-swift"
cd "$scratch/experiments/native-swift"
gen="$RUNNER_TEMP/xcodegen-2.46.0/xcodegen/bin/xcodegen"
test -x "$gen"
cat >> project.yml <<'YAML'

schemes:
  PongNativeSwiftDecisionPilot:
    build:
      targets:
        PongNativeSwift: all
        PongUITests: [test]
    test:
      config: Debug
      targets:
        - name: PongUITests
          parallelizable: false
YAML
"$gen" generate
device=$(xcrun simctl list devices available -j | python3 "$root/tests/coverage-native-swift/report-ios.py" simulator)
# Starting the simulator ourselves stops xcodebuild from owning its lifetime.
# If it nevertheless shuts down, boot this same simulator before container lookup.
xcrun simctl bootstatus "$device" -b
printf 'Swift app decision pilot source: %s\n' "$GITHUB_SHA"
xcodebuild -project PongNativeSwift.xcodeproj -scheme PongNativeSwiftDecisionPilot \
  -destination "platform=iOS Simulator,id=$device" -configuration Debug \
  -parallel-testing-enabled NO -derivedDataPath "$scratch/derived" \
  -resultBundlePath "$scratch/branch-ui.xcresult" CODE_SIGNING_ALLOWED=NO \
  ENABLE_DEBUG_DYLIB=NO test | tee "$scratch/ui.log"
if ! sandbox=$(xcrun simctl get_app_container "$device" com.intrepion.pong.native.swift data); then
  xcrun simctl bootstatus "$device" -b
  sandbox=$(xcrun simctl get_app_container "$device" com.intrepion.pong.native.swift data)
fi
[[ -d "$sandbox" && -s "$sandbox/Library/Caches/pong-report-only-decisions.tsv" ]]
python3 "$tools/report-app-decisions.py" "$scratch/app-probe-manifest.json" "$sandbox/Library/Caches/pong-report-only-decisions.tsv"
test -z "$(git -C "$root" status --porcelain --untracked-files=no)"
