const assert = require('node:assert/strict');
const { once } = require('node:events');
const { readFile, writeFile } = require('node:fs/promises');
const { createServer } = require('node:http');
const { join } = require('node:path');
const { chromium } = require('../coverage-ts-canvas/node_modules/playwright');

const [dist, cleanupDist, profileDir] = process.argv.slice(2);
assert.ok(dist, 'Usage: node browser.cjs <built Leptos dist> [cleanup fixture dist] [profile output directory]');
const mime = new Map([
  ['index.html', 'text/html'], ['boot.js', 'text/javascript'],
  ['app.js', 'text/javascript'], ['app_bg.wasm', 'application/wasm'], ['favicon.svg', 'image/svg+xml'],
]);

async function main() {
  const server = createServer(async (req, res) => {
    const pathname = new URL(req.url, 'http://127.0.0.1').pathname;
    const cleanup = pathname.startsWith('/cleanup/');
    const file = cleanup ? pathname.slice('/cleanup'.length) : pathname;
    const name = file === '/' ? 'index.html' : file.slice(1);
    if (!mime.has(name) || (cleanup && !cleanupDist)) return res.writeHead(404).end();
    try {
      const body = await readFile(join(cleanup ? cleanupDist : dist, name));
      res.writeHead(200, { 'Content-Type': mime.get(name) }).end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  let browser;
  const errors = [];
  try {
    browser = await chromium.launch({
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE,
      chromiumSandbox: !process.env.GITHUB_ACTIONS,
    });
    async function open(query = '', options = {}) {
      const context = await browser.newContext({ viewport: { width: 1040, height: 920 }, ...options });
      await context.route('**/*', route => route.request().url().startsWith(origin + '/')
        ? route.continue() : route.abort());
      const page = await context.newPage();
      page.on('pageerror', error => errors.push(error.message));
      const start = Date.UTC(2026, 0, 1);
      await page.clock.install({ time: start });
      await page.clock.pauseAt(start + 2000);
      if (query === 'cleanup/') await page.addInitScript(() => {
        const prototype = EventTarget.prototype;
        const add = prototype.addEventListener, remove = prototype.removeEventListener;
        const watched = new Map([['blur', new Set()], ['visibilitychange', new Set()]]);
        const observed = (target, type) => (type === 'blur' && target === window)
          || (type === 'visibilitychange' && target === document);
        prototype.addEventListener = function (type, listener, ...args) {
          const result = add.call(this, type, listener, ...args);
          if (observed(this, type)) watched.get(type).add(listener);
          return result;
        };
        prototype.removeEventListener = function (type, listener, ...args) {
          const result = remove.call(this, type, listener, ...args);
          if (observed(this, type)) watched.get(type).delete(listener);
          return result;
        };
        globalThis.testWindowListenerCounts = () => [...watched.values()].map(set => set.size);
      });
      await page.goto(origin + '/' + query);
      await page.getByRole('heading', { name: 'Pong • Leptos' }).waitFor();
      return page;
    }
    async function finish(page, name) {
      if (profileDir) {
        const bytes = await page.evaluate(() => globalThis.capturePongProfile());
        assert.ok(bytes.length > 0);
        await writeFile(join(profileDir, name + '.profraw'), Buffer.from(bytes));
      }
      await page.context().close();
    }
    const y = async page => Number(await page.locator('svg rect[x="32"]').getAttribute('y'));
    const state = page => page.getByRole('status').innerText();
    const running = /First to seven/;
    const paused = /Paused/;
    const ready = /Press Enter or Start/;
    const desktop = await open('?unrelated=scripted-test');
    const root = desktop.locator('main');
    const start = desktop.getByRole('button', { name: 'Start / Restart' });
    const pause = desktop.getByRole('button', { name: 'Pause / Resume' });
    const up = desktop.getByRole('button', { name: '▲ Hold' });
    const down = desktop.getByRole('button', { name: '▼ Hold' });
    assert.match(await state(desktop), ready);
    await root.focus();
    await desktop.keyboard.press('KeyZ');
    assert.match(await state(desktop), ready);
    await start.focus();
    await desktop.keyboard.press('KeyZ');
    assert.match(await state(desktop), ready);
    await desktop.keyboard.press('Enter');
    assert.match(await state(desktop), running);
    await pause.focus();
    await desktop.keyboard.press('Space');
    assert.match(await state(desktop), paused);
    await desktop.keyboard.press('Enter');
    assert.match(await state(desktop), running);

    for (const [button, key, direction] of [[up, 'Enter', -1], [down, 'Space', 1]]) {
      await button.focus();
      await desktop.keyboard.press('KeyZ');
      const before = await y(desktop);
      await desktop.keyboard.down(key);
      await desktop.keyboard.down(key);
      await desktop.clock.runFor(100);
      await desktop.keyboard.up(key);
      const after = await y(desktop);
      assert.ok((after - before) * direction > 20);
      await desktop.clock.runFor(65);
      assert.equal(await y(desktop), after);
      await button.evaluate(el => el.click());
      await desktop.clock.runFor(40);
      assert.ok(((await y(desktop)) - after) * direction > 0);
      const stopped = await y(desktop);
      for (const end of ['pointercancel', 'pointerleave', 'pointerup']) {
        await button.dispatchEvent('pointerdown', { pointerId: 7, pointerType: 'touch', bubbles: true });
        await button.dispatchEvent(end, { pointerId: 7, pointerType: 'touch', bubbles: true });
        await desktop.clock.runFor(55);
        // A very short down/up intentionally steps once; cancellations do not.
        if (end !== 'pointerup') assert.equal(await y(desktop), stopped);
      }
      const afterRelease = await y(desktop);
      await button.dispatchEvent('click', { detail: 1, bubbles: true });
      await desktop.clock.runFor(50);
      assert.equal(await y(desktop), afterRelease);
    }
    await root.focus();
    await desktop.keyboard.down('KeyW');
    await desktop.clock.runFor(55);
    await desktop.evaluate(() => window.dispatchEvent(new Event('blur')));
    assert.match(await state(desktop), paused);
    await desktop.keyboard.press('Space');
    const blurred = await y(desktop);
    await desktop.clock.runFor(55);
    assert.equal(await y(desktop), blurred);
    await desktop.keyboard.up('KeyW');
    assert.match(await state(desktop), running);
    // Chromium is foreground in this test; exercise the browser event deterministically.
    for (const hidden of [false, true]) {
      await desktop.evaluate(hidden => {
        Object.defineProperty(document, 'hidden', { configurable: true, value: hidden });
        try { document.dispatchEvent(new Event('visibilitychange')); }
        finally { Reflect.deleteProperty(document, 'hidden'); }
      }, hidden);
      assert.match(await state(desktop), hidden ? paused : running);
    }
    await desktop.keyboard.press('Space');
    await up.focus();
    await down.focus();
    assert.match(await state(desktop), running);
    await desktop.evaluate(() => {
      const outside = document.createElement('button');
      document.body.append(outside);
      outside.focus();
    });
    assert.match(await state(desktop), paused);
    await finish(desktop, 'desktop');

    const touch = await open('', { viewport: { width: 390, height: 800 }, hasTouch: true, isMobile: true });
    await touch.getByRole('button', { name: 'Start / Restart' }).tap();
    const initial = await y(touch);
    await touch.getByRole('button', { name: '▲ Hold' }).tap();
    await touch.clock.runFor(65);
    const moved = await y(touch);
    assert.ok(moved < initial);
    await touch.clock.runFor(65);
    assert.equal(await y(touch), moved);
    await finish(touch, 'touch');

    const replay = await open('?scripted-test');
    assert.equal(await replay.locator('a[download]').count(), 0);
    await replay.keyboard.press('ArrowUp');
    await replay.clock.runFor(25500);
    const links = await replay.locator('a[download]').evaluateAll(elements => elements.map(link =>
      [link.download, decodeURIComponent(link.href.slice(link.href.indexOf(',') + 1))]));
    assert.equal(links.length, 7);
    const telemetry = links.find(([name]) => name === 'telemetry.jsonl');
    assert.ok(telemetry);
    const rows = telemetry[1].trim().split('\n').map(line => JSON.parse(line));
    assert.equal(rows.length, 13);
    assert.equal(rows.at(-1).tick, 1440);
    const frames = links.filter(([name]) => /^tick-\d{4}\.svg$/.test(name)).map(([, svg]) => svg);
    assert.equal(new Set(frames).size, 6);
    assert.ok(await replay.evaluate(frames => frames.every(svg => {
      const document = new DOMParser().parseFromString(svg, 'image/svg+xml');
      return document.documentElement.getAttribute('viewBox') === '0 0 900 500' && !!document.querySelector('circle');
    }), frames));
    await finish(replay, 'replay');
    if (cleanupDist) {
      const fixture = await open('cleanup/');
      assert.deepEqual(await fixture.evaluate(() => globalThis.testWindowListenerCounts()), [1, 1]);
      await fixture.evaluate(async () => {
        const { dispose_test_app } = await import('/cleanup/app.js');
        dispose_test_app();
      });
      assert.equal(await fixture.locator('main').count(), 0);
      assert.deepEqual(await fixture.evaluate(() => globalThis.testWindowListenerCounts()), [0, 0]);
      // A lingering interval or callback would access disposed reactive state.
      await fixture.evaluate(() => {
        window.dispatchEvent(new Event('blur'));
        document.dispatchEvent(new Event('visibilitychange'));
      });
      await fixture.clock.runFor(100);
      await finish(fixture, 'cleanup');
      console.log('Leptos component disposal removes its global listeners.');
    }
    assert.deepEqual(errors, []);
    console.log('Leptos WebAssembly browser: keyboard, pointer, touch, focus/visibility, SVG, and replay passed.');
  } finally {
    try { if (browser) await browser.close(); }
    finally {
      const closed = once(server, 'close');
      server.close();
      await closed;
    }
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
