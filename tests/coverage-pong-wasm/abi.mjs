import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

assert.ok(process.argv[2], "Pass the freshly built portable WebAssembly module");
const bytes = await readFile(process.argv[2]);
const instantiate = async () => (await WebAssembly.instantiate(bytes, {})).instance.exports;
const values = api => Array.from({length: 8}, (_, index) => api.value(index));

function report(api) {
    const pointer = api.demo_report();
    const length = api.demo_report_len();
    assert.ok(pointer > 0 && length > 0 && pointer + length <= api.memory.buffer.byteLength);
    const snapshot = new Uint8Array(api.memory.buffer, pointer, length).slice();
    return JSON.parse(new TextDecoder().decode(snapshot));
}

test("compiled WebAssembly exposes live fields, pause states and reset without cross-instance leaks", async () => {
    const a = await instantiate();
    const b = await instantiate();
    a.init(42);
    b.init(42);
    assert.deepEqual(values(a), [250, 250, 450, 250, 0, 0, 0, 0]);
    assert.equal(a.value(99), 0);
    a.start();
    const started = values(a);
    assert.equal(started[6], 1);
    assert.ok(started[7] > 0);
    for (let i = 0; i < 24; i++) a.step(1 / 120, -1);
    assert.ok(a.value(0) < 250);
    assert.equal(b.value(6), 0);
    a.pause();
    const paused = values(a);
    assert.equal(paused[6], 2);
    a.step(0.033, 1);
    assert.deepEqual(values(a), paused);
    a.toggle_pause();
    a.step(0.033, 1);
    assert.equal(a.value(6), 1);
    assert.ok(a.value(0) > paused[0]);
    for (let tick = 0; tick < 20000 && a.value(6) !== 3; tick++) a.step(1 / 120, 0);
    assert.equal(a.value(6), 3, "an actual match eventually enters the terminal state");
    assert.equal(Math.max(a.value(4), a.value(5)), 7);
    const end = report(a);
    assert.equal(end.state, "Over");
    assert.deepEqual(values(a).slice(0, 7),
        [end.player, end.cpu, ...end.ball.slice(0, 2), ...end.scores, 3].map(Math.fround));
    assert.equal(a.value(0xffff_ffff), 0, "unmapped index stays zero in a completed match");
    a.start();
    assert.deepEqual([a.value(0), a.value(4), a.value(5), a.value(6)], [250, 0, 0, 1]);
});

test("compiled replay exports coherent snapshots and finite capture checkpoints", async () => {
    const player = await instantiate();
    player.demo_init();
    assert.equal(player.demo_tick(), 0);
    const first = report(player);
    assert.equal(first.tick, 0);
    assert.equal(first.state, "Ready");
    const captures = [];
    for (let tick = 0; !player.demo_finished() && tick < 1500; tick++) {
        player.demo_step();
        if (player.demo_capture_due()) captures.push(player.demo_tick());
    }
    assert.equal(player.demo_finished(), 1);
    assert.deepEqual(captures, [120, 240, 480, 600, 1320, 1440]);
    const last = report(player);
    assert.equal(last.tick, 1440);
    assert.equal(last.finished, true);
    assert.deepEqual(last.scores, [player.value(4), player.value(5)]);
    assert.ok(last.ball.every(Number.isFinite));
    player.demo_step();
    assert.equal(player.demo_tick(), 1440);
    assert.deepEqual(report(player), last);
    player.demo_init();
    assert.deepEqual(report(player), first);
});
