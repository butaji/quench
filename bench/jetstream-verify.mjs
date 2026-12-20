// Untimed semantic probes only. Never invoke the scoring driver.
// QUENCH=target/quench node bench/jetstream-verify.mjs /path/to/JetStream proxy-vue
import {strictEqual} from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {mkdtempSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {runInNewContext} from "node:vm";
import {modes, plans, source} from "./jetstream-suite.mjs";

// These plans are self-contained scripts. Other workloads may need host
// resources, additional setup or a different validation contract.
const probes = new Map([
    ["hash-map", ""], // run() throws on a wrong lookup total, key sum or value sum.
    ["octane-code-load", "return salt;"],
    ["proxy-mobx", ""],
    ["proxy-vue", ""],
    ["async-fs", "return [b.totalFileCount, b.totalDirCount, b.lastFileHash];"],
]);

function program(name) {
    if (!probes.has(name)) throw Error("No correctness probe for " + name);
    const plan = plans.find(p => p.name === name);
    if (!plan?.files.length || plan.preloadEntries.length) throw Error("Unexpected dependencies for " + name);
    const scripts = plan.files.map(path => source(path).toString());
    // Await the completion even for synchronous scripts. A missing completion
    // marker is a failure, including a process that exits with a pending job.
    scripts.push(`(async () => {
        const b = new Benchmark();
        if (b.prepareForNextIteration) await b.prepareForNextIteration();
        await b.runIteration(0);
        if (b.validate) b.validate(1);
        ${probes.get(name)}
    })().then(result => console.log(JSON.stringify(["completed", result])),
              error => console.log("FAILED", String(error)))`);
    return scripts.join("\n;\n");
}

const selected = process.argv.slice(3);
if (!selected.length) throw Error("Choose a workload from " + [...probes.keys()].join(", "));
const binary = process.env.QUENCH || "target/quench";
const dir = mkdtempSync(join(tmpdir(), "quench-js-verify-"));
try {
    for (const name of selected) {
        const script = program(name);
        let expected;
        await runInNewContext(script, {console: {log(line) { expected = line; }}});
        if (!expected?.startsWith('["completed",')) throw Error(name + " failed in Node: " + expected);
        const file = join(dir, name + ".js");
        writeFileSync(file, script);
        for (const flags of modes) {
            const actual = execFileSync(binary, [...flags, file], {encoding: "utf8"});
            strictEqual(actual.trim(), expected);
            console.log(name, flags[0] || "default", expected);
        }
    }
} finally {
    rmSync(dir, {recursive: true, force: true});
}
