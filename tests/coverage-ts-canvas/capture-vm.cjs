const vm = require("node:vm");
const fs = require("node:fs");
const coverage = [];
const runInNewContext = vm.runInNewContext;
vm.runInNewContext = function (code, context = {}, options) {
    try {
        return runInNewContext.call(this, code, context, options);
    } finally {
        if (context.__coverage__) coverage.push(context.__coverage__);
    }
};
process.on("exit", () => {
    if (globalThis.__coverage__) coverage.push(globalThis.__coverage__);
    fs.writeFileSync(process.env.PONG_TS_NODE_COVERAGE, JSON.stringify(coverage));
});
