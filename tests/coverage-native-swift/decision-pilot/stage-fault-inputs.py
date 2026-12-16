from pathlib import Path
import shutil
import sys
import json

package = Path(sys.argv[1]).resolve()
tools = Path(__file__).resolve().parent
manifest = json.loads((package.parents[1]/"app-probe-manifest.json").read_text())
assert set(manifest["sources"]) == {"PongApp.swift", "ScriptedDemo.swift"}
src = package/"App/ScriptedDemo.swift"
s = src.read_text()
for old,new in [
    ('forResource: "smoke-v1"', 'forResource: PongReportFaultFixtures.resourceName("smoke-v1")'),
    ('let output = root.appendingPathComponent', 'let output = PongReportFaultFixtures.outputRoot(root).appendingPathComponent'),
    ('pongReportOptional("demo.png", pongReportOptional("demo.image", renderer.uiImage)?.pngData())',
     'pongReportOptional("demo.png", PongReportFaultFixtures.png(pongReportOptional("demo.image", PongReportFaultFixtures.image(renderer.uiImage))?.pngData()))'),
    ('if pongReportBoolean("demo.captureDue", state.captureDue) { try capture(state) }',
     'if pongReportBoolean("demo.captureDue", state.captureDue) { PongReportFaultFixtures.prepareCapture(directory); try capture(state) }'),
]:
    assert s.count(old)==1,old
    s=s.replace(old,new)
src.write_text(s)
for name,folder in [("PongReportFaultFixtures.swift", "App"), ("PongProbeFailureUITests.swift", "UITests"), ("WinningReplayUITest.swift", "UITests")]:
    path=package/folder/name
    assert not path.exists(),path
    shutil.copyfile(tools/name,path)

fixture = package/"App/Resources/coverage-winning-replay.txt"
assert not fixture.exists(), fixture
shutil.copyfile(tools/"winning-replay.txt", fixture)
