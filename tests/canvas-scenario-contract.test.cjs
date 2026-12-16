const { test } = require("node:test");
const assert = require("node:assert/strict");
const { parseScenario, createScriptedReplay, createGame } = require("../game.js");

const header = "schema 1\nid short-match\nseed 42\nstep_hz 120\nend_tick 10\nreport_every 1";
test("scenario imports reject bad timing without silently accepting truncated replays", () => {
    const without = key => header.split("\n").filter(line=>!line.startsWith(key+" ")).join("\n");
    for(const key of ["id","schema","seed","step_hz","end_tick","report_every"]) assert.throws(()=>parseScenario(without(key)));
    for(const seed of ["-1","1.2","4294967296","99999999999999999"]) {
        assert.throws(()=>parseScenario(header.replace("seed 42","seed "+seed)),/Invalid unsigned/);
    }
    for(const extra of [
        "event 10 start", "event 3 start\nevent 1 pause", "input 5 5 1", "input 5 11 1",
        "capture 0", "capture 11", "capture 4\ncapture 4",
    ]) assert.throws(()=>parseScenario(header+"\n"+extra),/ranges\/order/);
});

test("pause commands before the first serve do not start a game; invalid frame times do not advance", () => {
    const replay = createScriptedReplay(parseScenario(header+
        "\nevent 0 pause\nevent 1 toggle_pause\nevent 2 start\nevent 3 toggle_pause\nevent 4 pause\nevent 5 toggle_pause"));
    replay.frame(300); replay.frame(NaN); replay.frame(299);
    assert.equal(replay.tick,0);
    for(let i=0;i<6;i++) replay.step();
    assert.deepEqual(replay.reports.map(report=>report.state),["ready","ready","ready","playing","paused","paused","playing"]);
});

test("a missed player return serves toward the computer until the computer wins", () => {
    const game = createGame(()=>0.5);
    game.start();
    game.serve=0;
    game.ball={x:-9,y:18,vx:-300,vy:0};
    game.step(1/120);
    assert.deepEqual(game.scores,[0,1]);
    assert.ok(game.ball.vx>0 && game.serve>0);
    game.scores=[3,6];
    game.serve=0;
    game.ball={x:-9,y:18,vx:-300,vy:0};
    game.step(1/120);
    assert.equal(game.state,"over");
    assert.deepEqual(game.scores,[3,7]);
});

test("browser startup reports invalid markup and unsupported Canvas drawing explicitly", () => {
    const fs = require("node:fs");
    const path = require("node:path");
    const vm = require("node:vm");
    const script = fs.readFileSync(path.join(__dirname,"../game.js"),"utf8");
    class Canvas { getContext() { return null; } }
    for (const [found, expected] of [
        [null, /Missing or invalid game element: #court/],
        [new Canvas(), /Canvas 2D rendering is unavailable/],
    ]) {
        assert.throws(() => vm.runInNewContext(script, {
            document: { querySelector: () => found },
            HTMLCanvasElement: Canvas,
        }), expected);
    }
});
