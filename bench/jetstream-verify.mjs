// Untimed semantic probes only. Never invoke the scoring driver.
// QUENCH=target/quench node bench/jetstream-verify.mjs /path/to/JetStream hash-map-primitives hash-map
import {strictEqual} from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {mkdtempSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {runInNewContext} from "node:vm";
import {modes, plans, source} from "./jetstream-suite.mjs";

// Exercise the pinned implementation separately from run(). Multiples of
// 4096 share a bucket throughout this test. "Aa" and "BB" hash identically.
function hashMapPrimitives() {
    const map = new HashMap();
    const keys = [0, -1, 2147483647, -2147483648, 1.5, 2 ** 40, "key", "Aa", "BB", true, false, null, undefined];
    for (let i = 1; i <= 256; ++i) keys.push(i * 4096);
    function snapshot() {
        let sum = 0, count = 0, iterated = 0;
        for (let i = 0; i < keys.length; ++i) sum += map.get(keys[i]);
        for (let it = map.entrySet().iterator(); it.hasNext();) {
            const entry = it.next();
            if (entry.value !== map.get(entry.key)) throw Error("iterator and lookup disagree");
            ++count;
            iterated += entry.value;
        }
        return [sum, map.size(), count, iterated];
    }
    for (let i = 0; i < keys.length; ++i) map.put(keys[i], i + 1);
    const states = [snapshot()];
    for (let i = 0; i < keys.length; i += 2) map.put(keys[i], i + 32);
    states.push(snapshot());
    for (let i = 0; i < keys.length; i += 3) map.remove(keys[i]);
    states.push(snapshot());
    map.clear();
    states.push(snapshot());
    return states;
}

// These plans are self-contained scripts. Other workloads may need host
// resources, additional setup or a different validation contract.
const probes = new Map([
    ["hash-map-primitives", {workload: "hash-map", check: hashMapPrimitives}],
    ["hash-map", {}], // run() throws on a wrong lookup total, key sum or value sum.
    ["octane-code-load", {result: "return salt;"}],
    ["proxy-mobx", {}],
    ["proxy-vue", {}],
    ["async-fs", {result: "return [b.totalFileCount, b.totalDirCount, b.lastFileHash];"}],
]);

function program(name) {
    if (!probes.has(name)) throw Error("No correctness probe for " + name);
    const probe = probes.get(name);
    const plan = plans.find(p => p.name === (probe.workload ?? name));
    if (!plan?.files.length || plan.preloadEntries.length) throw Error("Unexpected dependencies for " + name);
    const scripts = plan.files.map(path => source(path).toString());
    // Await the completion even for synchronous scripts. A missing completion
    // marker is a failure, including a process that exits with a pending job.
    const body = probe.check ? `return (${probe.check})();` : `
        const b = new Benchmark();
        if (b.prepareForNextIteration) await b.prepareForNextIteration();
        await b.runIteration(0);
        if (b.validate) b.validate(1);
        ${probe.result ?? ""}
    `;
    scripts.push(`(async () => {${body}})().then(result => console.log(JSON.stringify(["completed", result])),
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
