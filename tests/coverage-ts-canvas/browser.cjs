const assert = require("node:assert/strict");
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");
const { chromium } = require("playwright");

module.exports = async function verifyCanvas(repo, gameScript, {instrumented}) {
    const routes = new Map([
        ["/", ["text/html", fs.readFileSync(path.join(repo,"index.html"))]],
        ["/style.css", ["text/css", fs.readFileSync(path.join(repo,"style.css"))]],
        ["/game.js", ["text/javascript", gameScript]],
        ["/scenarios/smoke-v1.txt", ["text/plain", fs.readFileSync(path.join(repo,"scenarios/smoke-v1.txt"))]],
    ]);
    const server = http.createServer((req,res)=>{
        const asset = routes.get(new URL(req.url,"http://127.0.0.1").pathname);
        if(!asset) { res.writeHead(404).end(); return; }
        res.writeHead(200,{"Content-Type":asset[0]}).end(asset[1]);
    });
    await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
    let browser;
    const records = [];
    try {
        browser = await chromium.launch({
            ...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE ? {executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE} : {}),
            chromiumSandbox: process.env.GITHUB_ACTIONS !== "true",
        });
        const origin = "http://127.0.0.1:" + server.address().port;
        const page = await browser.newPage();
        const errors = [];
        page.on("pageerror",error=>errors.push(error.message));
        await page.route("**/*",route=>new URL(route.request().url()).origin===origin ? route.continue():route.abort());
        await page.clock.install({time:new Date("2026-12-15T20:00:00Z")});
        // Freeze wall-clock advancement between explicit frames and input events.
        await page.clock.pauseAt(new Date("2026-12-15T20:00:01Z"));
        await page.goto(origin);
        await page.clock.runFor(35);
        const status = () => page.locator("#status").textContent();
        const click = selector => page.locator(selector).evaluate(node=>node.click());
        const paddleTop = () => page.locator("#court").evaluate(canvas=>{
            const ctx=canvas.getContext("2d"), pixels=ctx.getImageData(36,0,1,500).data;
            for(let y=0;y<500;y++)if(pixels[y*4]===217&&pixels[y*4+1]===255&&pixels[y*4+2]===174)return y;
            return -1;
        });
        assert.equal(await status(),"Ready to play");
        await click("#start");
        await page.clock.runFor(35);
        assert.equal(await status(),"Next serve");
        const initial=await paddleTop();
        assert.ok(initial>=0,"paddle is drawn to the real canvas");
        await page.keyboard.down("w");
        await page.clock.runFor(100);
        const moved=await paddleTop();
        assert.ok(moved<initial,"held W moves the drawn paddle up");
        await page.keyboard.up("w");
        await page.clock.runFor(100);
        assert.equal(await paddleTop(),moved,"released W stops the paddle");
        await page.keyboard.down("s");
        await page.evaluate(()=>window.dispatchEvent(new Event("blur")));
        assert.equal(await status(),"Paused");
        await page.evaluate(()=>window.dispatchEvent(new Event("blur")));
        assert.equal(await status(),"Paused","repeated blur leaves the game paused");
        await page.clock.runFor(100);
        assert.equal(await paddleTop(),moved);
        await page.evaluate(()=>window.dispatchEvent(new Event("focus")));
        await click("#start");
        await page.clock.runFor(100);
        assert.notEqual(await status(),"Paused");
        assert.equal(await paddleTop(),moved,"resuming does not restore stale held movement");
        await page.keyboard.up("s");
        await page.keyboard.down("s");
        await page.clock.runFor(100);
        await page.keyboard.up("s");
        assert.ok(await paddleTop()>moved,"fresh movement works after focus returns");
        await page.locator("#up").focus();
        const beforeUnmappedKey=await paddleTop();
        await page.keyboard.press("ArrowLeft");
        await page.clock.runFor(35);
        assert.equal(await paddleTop(),beforeUnmappedKey,"unmapped key on a movement button does not move the paddle");
        await page.keyboard.down("Enter");
        await page.clock.runFor(85);
        await page.keyboard.up("Enter");
        const afterFocusedControl=await paddleTop();
        assert.ok(afterFocusedControl>=0);
        assert.notEqual(await status(),"Paused","focused movement button consumes Enter");
        await page.locator("#up").blur();
        await page.keyboard.press("Space");
        assert.equal(await status(),"Paused");
        await page.keyboard.press("Space");
        assert.notEqual(await status(),"Paused");
        const afterKey=await paddleTop();
        await click("#down");
        await page.clock.runFor(30);
        assert.ok(await paddleTop()>afterKey,"accessible activation moves the paddle");
        assert.deepEqual(errors,[]);
        const data=await page.evaluate(()=>globalThis.__coverage__);
        if(instrumented) records.push(data);
        else assert.equal(data,undefined);
        console.log("PASS real Canvas controls, release, focus pause/resume and fresh input");
        if(instrumented) {
            const response=page.waitForResponse(res=>res.url()===origin+"/scenarios/smoke-v1.txt");
            await page.goto(origin+"/?scripted-test");
            assert.equal((await response).status(),200);
            await page.clock.runFor(150);
            assert.equal(await status(),"Next serve");
            await page.evaluate(()=>window.dispatchEvent(new Event("blur")));
            assert.equal(await status(),"Next serve","scripted replay ignores live focus changes");
            await page.evaluate(()=>window.dispatchEvent(new Event("focus")));
            await page.clock.runFor(24000);
            const link=page.locator('a[download="pong-original-ts-demo.json"]');
            assert.equal(await link.count(),1);
            const evidence=await link.evaluate(async link=>await (await fetch(link.href)).json());
            assert.equal(evidence.reports.length,13);
            assert.ok(evidence.captures.length>0);
            assert.ok(evidence.captures.every(capture=>capture.png.startsWith("data:image/png;base64,")));
            assert.equal(new Set(evidence.captures.map(capture=>capture.tick)).size,evidence.captures.length);
            assert.deepEqual(errors,[]);
            records.push(await page.evaluate(()=>globalThis.__coverage__));
            console.log("PASS real scripted Canvas replay with verified in-memory frame evidence");
            for (const [variant, expected, score] of [
                ["win", "You won the match", ["7", "0"]],
                ["loss", "Computer wins the match", ["0", "7"]],
            ]) {
                const routePath = origin + "/scenarios/smoke-v1.txt";
                const body = fs.readFileSync(path.join(__dirname,"fixtures",variant+".txt"),"utf8");
                await page.route(routePath,route=>route.fulfill({contentType:"text/plain",body}),{times:1});
                const loaded=page.waitForResponse(reply=>reply.url()===routePath);
                await page.goto(origin+"/?scripted-test");
                await (await loaded).finished();
                await page.clock.runFor(47500);
                assert.equal(await status(),expected);
                assert.deepEqual(await page.locator("#you, #cpu").allTextContents(),score);
                assert.match(await page.locator("#start").textContent(),/Play again/);
                records.push(await page.evaluate(()=>globalThis.__coverage__));
                console.log(`PASS real Canvas end screen and final score: ${variant}`);
            }
            assert.deepEqual(errors,[]);
        }
        return records;
    } finally {
        await browser?.close();
        await new Promise(resolve=>server.close(resolve));
    }
};
