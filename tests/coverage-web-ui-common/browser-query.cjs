const assert = require('node:assert/strict');
const { readFile, writeFile } = require('node:fs/promises');
const { once } = require('node:events');
const { createServer } = require('node:http');
const { join } = require('node:path');
const { chromium } = require('../coverage-ts-canvas/node_modules/playwright');

const [dist, profileDir] = process.argv.slice(2);
const code = "import init from './query.js'; const wasm = await init();";
const profileCode = "function profile(wasm) { if (!wasm.capture_profile) return null; const length = wasm.capture_profile(), pointer = wasm.profile_ptr(); if (!length || pointer + length > wasm.memory.buffer.byteLength) throw Error('Invalid profile buffer'); return Array.from(new Uint8Array(wasm.memory.buffer, pointer, length)); }";
const files = new Map([
  ['/', ['text/html', '<!doctype html><meta charset="utf-8"><script type="module" src="/boot.js"></script>']],
  ['/boot.js', ['text/javascript', code + profileCode + 'globalThis.probe = wasm; globalThis.probeProfile = () => profile(wasm);']],
  ['/worker.js', ['text/javascript', code + profileCode + "postMessage({hasWindow: typeof window !== 'undefined', scripted: wasm.default_session_is_scripted(), replay: wasm.drive_default_replay(), profile: profile(wasm)});"]],
  ['/query.js', ['text/javascript']],
  ['/query_bg.wasm', ['application/wasm']],
]);

async function main() {
  const server = createServer(async (req, res) => {
    const pathname = new URL(req.url, 'http://127.0.0.1').pathname;
    if (!files.has(pathname)) return res.writeHead(404).end();
    const [mime, body] = files.get(pathname);
    try {
      res.writeHead(200, { 'Content-Type': mime }).end(body ?? await readFile(join(dist, pathname.slice(1))));
    } catch {
      res.destroy();
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  let browser;
  try {
    browser = await chromium.launch({
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE,
      chromiumSandbox: !process.env.GITHUB_ACTIONS,
    });
    const errors = [];
    const page = await browser.newPage();
    page.on('pageerror', err => errors.push(err.message));
    await page.route('**/*', route => route.request().url().startsWith(origin + '/')
      ? route.continue() : route.abort());
    for (const [index, [query, scripted]] of [
      ['', false], ['?unrelated=scripted-test', false], ['?scripted-testing', false],
      ['?SCRIPTED-TEST', false], ['?scripted-test', true], ['?other=1&scripted-test=0', true],
    ].entries()) {
      await page.goto(origin + '/' + query);
      await page.waitForFunction(() => Boolean(globalThis.probe), undefined, { timeout: 10000 });
      const actual = await page.evaluate(() => [
        probe.default_session_is_scripted(), probe.drive_default_replay(),
      ]);
      assert.deepEqual(actual, scripted ? [1, (13 << 16) | 6] : [0, 0], query);
      if (profileDir) {
        const profile = await page.evaluate(() => globalThis.probeProfile());
        assert.ok(profile?.length);
        await writeFile(join(profileDir, 'page-' + index + '.profraw'), Buffer.from(profile));
      }
    }
    const fromWorker = await page.evaluate(() => new Promise((resolve, reject) => {
      const worker = new Worker('/worker.js', { type: 'module' });
      const timeout = setTimeout(() => { worker.terminate(); reject(Error('Worker timed out')); }, 5000);
      worker.onmessage = event => { clearTimeout(timeout); worker.terminate(); resolve(event.data); };
      worker.onerror = error => { clearTimeout(timeout); worker.terminate(); reject(new Error(error.message)); };
    }));
    const { profile: workerProfile, ...workerMode } = fromWorker;
    assert.deepEqual(workerMode, { hasWindow: false, scripted: 0, replay: 0 });
    if (profileDir) {
      assert.ok(workerProfile?.length);
      await writeFile(join(profileDir, 'worker.profraw'), Buffer.from(workerProfile));
    }
    assert.deepEqual(errors, []);
    console.log('Shared web controller verified exact browser query matching, complete replay, and no-window fallback.');
  } finally {
    await browser?.close();
    await new Promise(resolve => server.close(resolve));
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
