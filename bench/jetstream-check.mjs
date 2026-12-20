// Check syntax and lowering. Set QUENCH to also verify shell registration.
// Never initialize or start the driver, or evaluate a workload.
// git clone --branch JetStream3.0 https://github.com/WebKit/JetStream.git
// QX=target/debug/qx node bench/jetstream-check.mjs /path/to/JetStream
import {deepStrictEqual} from "node:assert/strict";
import {execFileSync, spawnSync} from "node:child_process";
import {mkdtempSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {runInNewContext} from "node:vm";
import {inflateSync} from "node:zlib";

const revision = "06785cf861ac44855f168cbbe829278c2802e6de";
const root = process.argv[2];
if (!root) throw Error("Expected a JetStream 3.0 repository path");
const qx = process.env.QX || "target/debug/qx";

// Read every file directly from the pinned tree, including the suite registration code.
function source(path) {
    const blob = execFileSync("git", ["-C", root, "show", revision + ":" + path.replace(/^\.\//, "")],
        {maxBuffer: 256 * 1024 * 1024});
    return path.endsWith(".z") ? inflateSync(blob) : blob;
}

const driver = source("JetStreamDriver.js");
const settings = {
    isInBrowser: false,
    JetStreamParams: {testList: [], prefetchResources: false, testIterationCountMap: {}, testWorstCaseCountMap: {}},
};
const registration = `"use strict";
Object.assign(globalThis, ${JSON.stringify(settings)});
${driver}
`;
const context = {};
runInNewContext(registration, context, {filename: "JetStreamDriver.js"});
const plans = context.JetStream.benchmarks;
if (!plans.length) throw Error("No default shell workloads registered");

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
    for (const flags of [[], ["--no-jit"]]) {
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
