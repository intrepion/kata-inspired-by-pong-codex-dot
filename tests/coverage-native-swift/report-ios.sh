#!/usr/bin/env bash
# Hosted simulator coverage only; ordinary mobile build/signing does not use this spec.
set -euo pipefail
scratch=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/pong-ios-coverage.XXXXXXXX")
stub=$(mktemp ./coverage-spec.XXXXXXXX)
spec="$stub.yml"
mv -- "$stub" "$spec"
trap 'rm -f -- "$spec"' EXIT
cat project.yml >"$spec"
cat >>"$spec" <<'YAML'

schemes:
  PongNativeSwiftCoverage:
    build:
      targets:
        PongNativeSwift: all
        PongUITests: [test]
    test:
      config: Debug
      gatherCoverageData: true
      targets:
        - name: PongUITests
          parallelizable: false
YAML
"${RUNNER_TEMP}/xcodegen-2.46.0/xcodegen/bin/xcodegen" generate --spec "$spec"
simulator=$(xcrun simctl list devices available -j | python3 ../../tests/coverage-native-swift/report-ios.py simulator)
printf 'Swift UI coverage source: %s\n' "$(git rev-parse HEAD)"
printf 'Simulator: %s\n' "$simulator"
xcodebuild -project PongNativeSwift.xcodeproj -scheme PongNativeSwiftCoverage \
  -destination "platform=iOS Simulator,id=$simulator" -configuration Debug \
  -parallel-testing-enabled NO -enableCodeCoverage YES \
  -derivedDataPath "$scratch/derived" -resultBundlePath "$scratch/result.xcresult" \
  CODE_SIGNING_ALLOWED=NO ENABLE_DEBUG_DYLIB=NO test | tee "$scratch/test.log"
xcrun xccov view --report --json "$scratch/result.xcresult" >"$scratch/coverage.json"
swift test --scratch-path "$scratch/swiftpm" --jobs 3 --enable-code-coverage
core=$(swift test --scratch-path "$scratch/swiftpm" --show-codecov-path)
[[ "$core" == "$scratch/swiftpm/"* && -s "$core" ]]
python3 ../../tests/coverage-native-swift/report-ios.py report "$scratch/coverage.json" "$core"

# Print locations for whichever authored source files Xcode actually archived.
xcrun xccov view --archive --file-list "$scratch/result.xcresult" >"$scratch/ui-file-list"
for source in App/*.swift Sources/PongCore/*.swift; do
  if grep -Fxq "$PWD/$source" "$scratch/ui-file-list"; then
    printf '\nSwift iOS coverage archive: %s\n' "$source"
    xcrun xccov view --archive --file "$PWD/$source" "$scratch/result.xcresult"
  else
    printf 'No iOS archive row for %s\n' "$source"
  fi
done

# xccov reports lines only. Attempt an independent LLVM export for authored
# branch counters; an absent profile or mapping is not a passing branch result.
profile=$(find "$scratch/derived" -name '*.profdata' -type f -print -quit)
binary="$scratch/derived/Build/Products/Debug-iphonesimulator/PongNativeSwift.app/PongNativeSwift"
if [[ -n "$profile" && -f "$binary" ]] &&
   xcrun llvm-cov export -instr-profile "$profile" "$binary" >"$scratch/llvm.json"; then
  python3 ../../tests/coverage-native-swift/report-ios.py branches "$scratch/llvm.json"
else
  printf '%s\n' 'Swift iOS branches: unavailable (no usable LLVM profile)'
fi
