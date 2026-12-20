// Check syntax and lowering. Set QUENCH to also verify shell registration.
// Never initialize or start the driver, or evaluate a workload.
// git clone --branch JetStream3.0 https://github.com/WebKit/JetStream.git
// QX=target/debug/qx node bench/jetstream-check.mjs /path/to/JetStream
import {deepStrictEqual} from "node:assert/strict";
import {execFileSync, spawnSync} from "node:child_process";
import {mkdtempSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {modes, plans, registration, source} from "./jetstream-suite.mjs";

const qx = process.env.QX || "target/debug/qx";
const dir = mkdtempSync(join(tmpdir(), "qx-js-check-"));
const file = join(dir, "script.js");

// Compare ordered scripts, preload declarations and scoring settings.
// Reading this metadata does not load any resources or run iterations.
function manifest(benchmarks) {
    return benchmarks.map(b => [b.name, b.files, b.preloadEntries, b.iterations, b.worstCaseCount]);
}

function checkRegistration(binary) {
    const expected = JSON.parse(JSON.stringify(manifest(plans)));
    writeFileSync(file, registration + `console.log(JSON.stringify((${manifest})(JetStream.benchmarks)));
`);
    for (const flags of modes) {
        const mode = flags[0] || "default";
        const output = execFileSync(binary, [...flags, file], {encoding: "utf8"});
        deepStrictEqual(JSON.parse(output), expected, "JetStream registration differs in " + mode);
        console.error("REGISTERED", mode, expected.length);
    }
}

const checked = new Map();
function check(path) {
    if (!checked.has(path)) {
        writeFileSync(file, source(path));
        const result = spawnSync(qx, ["js", "--check", file], {encoding: "utf8"});
        if (result.error) throw result.error;
        if (result.status !== 0) {
            process.exitCode = 1;
            console.error(path, result.stderr.replaceAll(file, path).trim() || result.signal || result.status);
        }
        checked.set(path, result.status === 0);
    }
    return checked.get(path);
}

try {
    const common = ["cli.js", "utils/shell-config.js", "utils/params.js", "JetStreamDriver.js"];
    const harnessOK = common.map(check).every(Boolean);
    if (harnessOK && process.env.QUENCH) checkRegistration(process.env.QUENCH);
    for (const plan of plans) {
        if (!plan.files?.length) throw Error("Missing scripts for " + plan.name);
        const ok = plan.files.map(check).every(Boolean) && harnessOK;
        console.log(ok ? "PARSED" : "FAILED", plan.name);
    }
} finally {
    rmSync(dir, {recursive: true, force: true});
}
