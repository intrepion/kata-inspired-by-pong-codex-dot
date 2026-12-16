const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { createRequire } = require("node:module");

const tools = createRequire(path.resolve(__dirname, "../coverage-ts-canvas/package.json"));
const { chromium } = tools("playwright");
const { createCoverageMap } = tools("istanbul-lib-coverage");
const { createInstrumenter } = tools("istanbul-lib-instrument");
const client = path.resolve(__dirname, "../../clients/web-wasm");
const source = ["app.js", "input.mjs"];
const read = file => fs.readFileSync(path.join(client, file));
const wasm = fs.readFileSync(process.argv[2]);
const coverage = createCoverageMap({});
const instrumented = new Map();
for (const file of source) {
    const instrument = createInstrumenter({esModules:true, coverageGlobalScope:"globalThis", coverageGlobalScopeFunc:false});
    instrumented.set(file, instrument.instrumentSync(read(file).toString("utf8"), file));
    coverage.addFileCoverage(instrument.lastFileCoverage());
}

function unit() {
    const w = fs.mkdtempSync(path.join(os.tmpdir(), "wasm-browser-coverage-"));
    try {
        fs.writeFileSync(path.join(w,"input.mjs"), instrumented.get("input.mjs"));
        fs.copyFileSync(path.join(client,"input.test.mjs"), path.join(w,"input.test.mjs"));
        fs.writeFileSync(path.join(w,"collect.cjs"), 'process.on("exit",()=>require("node:fs").writeFileSync("coverage.json",JSON.stringify(globalThis.__coverage__)));');
        const result = spawnSync(process.execPath,
            ["--require","./collect.cjs","--test","--test-isolation=none","input.test.mjs"],
            {cwd:w,stdio:"inherit",timeout:20000});
        if (result.error) throw result.error;
        assert.equal(result.status,0);
        coverage.merge(JSON.parse(fs.readFileSync(path.join(w,"coverage.json"),"utf8")));
    } finally {
        fs.rmSync(w,{recursive:true,force:true});
    }
}

async function browserCases(browser, origin, realFiles) {
    const page = await browser.newPage();
    try {
        page.setDefaultTimeout(6000);
        await page.route("**/*", route => new URL(route.request().url()).origin===origin ? route.continue():route.abort());
        const errors=[];
        page.on("pageerror",error=>errors.push(error.message));
        await page.clock.install({time:new Date("2026-12-15T20:00:00Z")});
        await page.clock.pauseAt(new Date("2026-12-15T20:00:01Z"));
        await page.addInitScript(()=>{crypto.getRandomValues=array=>{array.fill(42);return array;};});
        const status=()=>page.locator("#status").textContent();
        const state=async name=>assert.match(await status(),new RegExp("· "+name+"$"));
        const focus=selector=>page.locator(selector).evaluate(node=>node.focus());
        const click=selector=>page.locator(selector).evaluate(node=>node.click());
        const advance=async(ms=40)=>{await page.clock.runFor(ms);};
        const load=async(suffix="",missing=false)=>{
            const response=page.waitForResponse(reply=>reply.url()===origin+"/pong_wasm.wasm");
            await page.goto(origin+"/"+suffix);
            await (await response).finished();
            for(let attempt=0;attempt<80;attempt++){
                await advance(20);
                const text=await status();
                if(missing ? text.startsWith("Build the WASM") : text.startsWith("You ")) return;
            }
            throw Error("Browser bootstrap did not settle: "+JSON.stringify(await status())+" "+errors.join("; "));
        };
        const paddle=()=>page.locator("#court").evaluate(canvas=>{
            const px=canvas.getContext("2d").getImageData(36,0,1,500).data;
            for(let y=0;y<500;y++)if(px[y*4]===217&&px[y*4+1]===255&&px[y*4+2]===174)return y;
            return -1;
        });
        const take=async()=>{
            const counters=await page.evaluate(()=>globalThis.__coverage__);
            if(realFiles) assert.equal(counters,undefined);
            else {assert.deepEqual(Object.keys(counters).sort(),source); coverage.merge(counters);}
        };
        await load();
        await state("Ready");
        await page.keyboard.press("Enter");
        await advance();
        await state("Playing");
        const begin=await paddle();
        assert.ok(begin>=0);
        await page.keyboard.down("w");
        await page.keyboard.down("w");
        await advance(100);
        await page.keyboard.up("w");
        const moved=await paddle();
        assert.ok(moved<begin);
        await advance(100);
        assert.equal(await paddle(),moved);
        await page.keyboard.down("s");
        await page.evaluate(()=>window.dispatchEvent(new Event("blur")));
        await advance();
        await state("Paused");
        assert.equal(await paddle(),moved);
        await page.keyboard.press("Enter");
        await advance(100);
        await state("Playing");
        assert.equal(await paddle(),moved,"stale held movement stays cleared after resuming");
        await page.keyboard.up("s");
        await page.keyboard.down("s");
        await advance(100);
        await page.keyboard.up("s");
        const resumed = await paddle();
        assert.ok(resumed>moved);
        await page.keyboard.press("Enter");
        await advance();
        assert.equal(await paddle(),resumed,"Enter during play does not restart");
        await page.evaluate(()=>{
            const edit=document.createElement("input");
            edit.id="coverage-edit";
            document.body.append(edit);
            edit.focus();
        });
        await page.keyboard.type("r ");
        assert.equal(await page.locator("#coverage-edit").inputValue(),"r ");
        await page.evaluate(()=>document.querySelector("#coverage-edit").remove());
        await advance();
        assert.equal(await paddle(),resumed,"typing into an editable field cannot restart or pause");

        const up=page.locator("#up");
        await up.evaluate(node=>node.scrollIntoView());
        const rect=await up.boundingBox();
        await page.mouse.move(rect.x+rect.width/2,rect.y+rect.height/2);
        await page.mouse.down();
        await advance(85);
        const dragged=await paddle();
        assert.ok(dragged<resumed,"pointer hold moves up in the real client");
        await page.mouse.up();
        await advance(80);
        assert.equal(await paddle(),dragged,"normal pointer release stops movement");
        // The document can lose capture while the physical button is still
        // held. Release must clear the source even before pointerup arrives.
        await up.evaluate(node=>node.addEventListener("pointerdown",event=>{
            node.dataset.activePointer=String(event.pointerId);
        },{once:true}));
        await page.mouse.down();
        await advance(55);
        assert.ok(await paddle()<dragged);
        await up.evaluate(node=>node.releasePointerCapture(Number(node.dataset.activePointer)));
        await page.mouse.move(rect.x+rect.width/2+1,rect.y+rect.height/2);
        await advance(35); // browser dispatches pending captured-event changes
        const afterCaptureLoss=await paddle();
        await advance(80);
        assert.equal(await paddle(),afterCaptureLoss);
        await page.mouse.up();

        const pointer = await page.context().newCDPSession(page);
        await pointer.send("Emulation.setTouchEmulationEnabled",{enabled:true,maxTouchPoints:1});
        const touch={x:rect.x+rect.width/2,y:rect.y+rect.height/2};
        await pointer.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints:[touch]});
        const beforeCancel=await paddle();
        await pointer.send("Input.dispatchTouchEvent",{type:"touchCancel",touchPoints:[]});
        await advance(80);
        assert.equal(await paddle(),beforeCancel,"a canceled touch cannot move once after release");
        await pointer.send("Emulation.setTouchEmulationEnabled",{enabled:false});
        await pointer.detach();

        await focus("#up");
        await page.keyboard.press("ArrowLeft");
        await page.keyboard.down("Enter");
        await page.keyboard.down("Enter");
        await advance(85);
        await page.keyboard.up("Enter");
        await state("Playing");
        await focus("#pause");
        await page.keyboard.press("Space");
        await advance();
        await state("Paused");
        await click("#pause");
        await advance();
        await state("Playing");
        await page.keyboard.press("r");
        await advance();
        assert.equal(await status(),"You 0 — 0 CPU · Playing");
        assert.equal(await paddle(),205);
        await page.evaluate(()=>{
            document.activeElement.blur();
            Object.defineProperty(document,"hidden",{configurable:true,value:true});
            document.dispatchEvent(new Event("visibilitychange"));
        });
        await advance();
        await state("Paused");
        await page.evaluate(()=>{
            delete document.hidden;
            document.dispatchEvent(new Event("visibilitychange"));
        });
        await advance();
        await state("Paused");
        await page.keyboard.press("Space");
        await advance();
        await state("Playing");
        assert.deepEqual(errors,[]);
        await take();
        console.log(`PASS ${realFiles?"shipped":"instrumented"} WASM browser controls and focus recovery`);

        if(!realFiles) {
            await load("?scripted-test");
            assert.equal(await page.locator("button:disabled").count(),4);
            await page.keyboard.press("r");
            await page.evaluate(()=>window.dispatchEvent(new Event("blur")));
            await advance(250);
            await state("Playing");
            const beforeDemoActions=await paddle();
            assert.ok(beforeDemoActions>0 && beforeDemoActions<205,
                      "the scripted paddle is moving before exercising disabled handlers");
            await page.evaluate(()=>{
                // Browser clicks on disabled buttons are suppressed. Call the registered
                // handlers too: the application must not accept stale/synthetic callbacks.
                document.querySelector("#start").onclick(new MouseEvent("click"));
                document.querySelector("#pause").onclick(new MouseEvent("click"));
                document.querySelector("#up").onpointerdown(new PointerEvent("pointerdown",
                    {pointerId:1024, pointerType:"touch", bubbles:true}));
            });
            await advance(40);
            await state("Playing");
            assert.ok(await paddle()<=beforeDemoActions,
                      "replay continues in the same direction instead of restarting");
            assert.deepEqual(errors,[]);
            console.log("PASS scripted replay ignores disabled-action handlers");
            await advance(14500);
            const evidence=await page.evaluate(()=>({
                finished:window.pongDemo.finished,
                captures:window.pongDemo.captures.map(({tick,png})=>[tick,png.startsWith("data:image/png;base64,")]),
                reports:window.pongDemo.reports.length,
                last:window.pongDemo.reports.at(-1),
            }));
            assert.equal(evidence.finished,true);
            assert.deepEqual(evidence.captures, [120,240,480,600,1320,1440].map(tick=>[tick,true]));
            assert.equal(evidence.reports,13);
            assert.equal(evidence.last.tick,1440);
            assert.equal(await page.locator('a[download="pong-wasm-smoke-v1.json"]').count(),1);
            assert.deepEqual(errors,[]);
            await take();
            console.log("PASS real WASM replay, six in-memory Canvas frames and thirteen telemetry reports");

            await page.route(origin+"/pong_wasm.wasm",route=>route.fulfill({status:404,body:"not built"}),{times:1});
            await load("",true);
            assert.equal(await status(),"Build the WASM module first (see desktop README).");
            assert.deepEqual(errors,[],"initialization failure is handled visibly");
            await take();
            console.log("PASS missing WASM displays the recovery message");
        }
    } finally {
        await page.close();
    }
}

async function run() {
    unit();
    const serve = async(realFiles,browser)=>{
        const assets = new Map([
            ["/",["text/html",read("index.html")]], ["/style.css",["text/css",read("style.css")]],
            ["/pong_wasm.wasm",["application/wasm",wasm]],
            ...source.map(file=>["/"+file, ["text/javascript",realFiles ? read(file):instrumented.get(file)]]),
        ]);
        const server=http.createServer((req,res)=>{
            const resource=assets.get(new URL(req.url,"http://127.0.0.1").pathname);
            if(!resource){res.writeHead(404).end();return;}
            res.writeHead(200,{"Content-Type":resource[0]}).end(resource[1]);
        });
        await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
        try {await browserCases(browser,"http://127.0.0.1:"+server.address().port,realFiles);}
        finally {await new Promise(resolve=>server.close(resolve));}
    };
    const browser=await chromium.launch({
        ...(process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE ? {executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE}:{}),
        chromiumSandbox:process.env.GITHUB_ACTIONS!=="true",
    });
    try {await serve(false,browser); await serve(true,browser);}
    finally {await browser.close();}
    assert.deepEqual(coverage.files().sort(),source);
    for(const file of source) {
        const { b: hits, branchMap } = coverage.fileCoverageFor(file).data;
        for(const [id, outcomes] of Object.entries(hits)) for(const [i,count] of outcomes.entries()) {
            if(!count) {
                const {loc, locations, type}=branchMap[id], start=locations[i].start.line===undefined ? loc.start:locations[i].start;
                console.log(`Uncovered branch: ${file}:${start.line}:${start.column+1} ${type}`);
            }
        }
    }
    const {lines,branches}=coverage.getCoverageSummary().data;
    console.log(JSON.stringify({scope:source,lines,branches}));
}
run().catch(error=>{console.error(error);process.exitCode=1;});
