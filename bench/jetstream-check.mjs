// Syntax and lowering only. Never initialize or start the driver, or evaluate a workload.
// git clone --branch JetStream3.0 https://github.com/WebKit/JetStream.git
// QX=target/debug/qx node bench/jetstream-check.mjs /path/to/JetStream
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
const context = {
    isInBrowser: false,
    JetStreamParams: {testList: [], prefetchResources: false, testIterationCountMap: {}, testWorstCaseCountMap: {}},
};
runInNewContext(driver.toString(), context, {filename: "JetStreamDriver.js"});
const plans = context.JetStream.benchmarks;
if (!plans.length) throw Error("No default shell workloads registered");

const dir = mkdtempSync(join(tmpdir(), "qx-js-check-"));
const file = join(dir, "script.js");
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
    for (const path of ["cli.js", "utils/shell-config.js", "utils/params.js", "JetStreamDriver.js"]) check(path);
    for (const plan of plans) {
        if (!plan.files?.length) throw Error("Missing scripts for " + plan.name);
        const ok = plan.files.map(check).every(Boolean);
        console.log(ok ? "PARSED" : "FAILED", plan.name);
    }
} finally {
    rmSync(dir, {recursive: true, force: true});
}
