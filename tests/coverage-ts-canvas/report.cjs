const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const { stripTypeScriptTypes } = require("node:module");
const os = require("node:os");
const path = require("node:path");
const { createCoverageMap } = require("istanbul-lib-coverage");
const { createInstrumenter } = require("istanbul-lib-instrument");
const verifyCanvas = require("./browser.cjs");

const repo = path.resolve(__dirname, "../..");
const files = ["game.test.js", "click-focus.test.js", "cpu-contact-target.test.js",
    "drag-geometry.test.cjs", "mixed-input.test.cjs", "scripted-load-failure.test.cjs", "canvas-scenario-contract.test.cjs"];
const source = "game.ts";
const text = fs.readFileSync(path.join(repo, source), "utf8");
const instrumenter = createInstrumenter({
    esModules: false, coverageGlobalScope: "globalThis", coverageGlobalScopeFunc: false,
    parserPlugins: ["typescript"],
});
const instrumented = stripTypeScriptTypes(instrumenter.instrumentSync(text, source), { mode: "transform" });
async function run() {
    const work = fs.mkdtempSync(path.join(os.tmpdir(), "pong-typescript-coverage-"));
    try {
        fs.mkdirSync(path.join(work, "tests"));
        for (const file of files) fs.copyFileSync(path.join(repo, "tests", file), path.join(work, "tests", file));
        fs.cpSync(path.join(repo, "scenarios"), path.join(work, "scenarios"), {recursive: true});
        fs.writeFileSync(path.join(work, "game.js"), instrumented);
        const coverageFile = path.join(work, "node-coverage.json");
        const result = spawnSync(process.execPath, [
            "--require", path.join(__dirname, "capture-vm.cjs"), "--test", "--test-isolation=none",
            ...files.map(file => path.join("tests", file)),
        ], {
            cwd: work, stdio: "inherit", env: {...process.env, PONG_TS_NODE_COVERAGE: coverageFile},
            timeout: 45000,
        });
        if (result.error) throw result.error;
        assert.equal(result.status, 0, "instrumented TypeScript tests");
        const map = createCoverageMap({});
        map.addFileCoverage(instrumenter.lastFileCoverage());
        for (const context of JSON.parse(fs.readFileSync(coverageFile, "utf8"))) map.merge(context);
        for (const context of await verifyCanvas(repo, instrumented, {instrumented:true})) {
            assert.deepEqual(Object.keys(context), [source]);
            map.merge(context);
        }
        await verifyCanvas(repo, fs.readFileSync(path.join(repo, "game.js")), {instrumented:false});
        assert.deepEqual(map.files(), [source]);
        const data = map.fileCoverageFor(source).data;
        for (const [id, outcomes] of Object.entries(data.b)) {
            for (const [index, count] of outcomes.entries()) {
                if (count === 0) {
                    const { loc, locations, type } = data.branchMap[id];
                    const { line, column } = locations[index].start.line === undefined ? loc.start : locations[index].start;
                    console.log(`Uncovered branch: ${source}:${line}:${column + 1} ${type}`);
                }
            }
        }
        const { lines, branches } = map.getCoverageSummary().data;
        console.log(JSON.stringify({scope: map.files(), lines, branches}));
    } finally {
        fs.rmSync(work, {recursive: true, force: true});
    }

}
run().catch(error => { console.error(error); process.exitCode = 1; });
