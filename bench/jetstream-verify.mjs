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
    // Track individual associations independently of the bucket layout.
    // Equal sums alone miss swapped values and repeated iterator entries.
    const expected = new Array(keys.length).fill(null);
    function snapshot() {
        let sum = 0, size = 0, count = 0, iterated = 0;
        for (let i = 0; i < keys.length; ++i) {
            const value = map.get(keys[i]);
            if (value !== expected[i]) throw Error("wrong lookup at key index " + i);
            if (value !== null) ++size;
            sum += value;
        }
        const seen = new Array(keys.length).fill(false);
        for (let it = map.entrySet().iterator(); it.hasNext();) {
            const entry = it.next();
            const i = keys.indexOf(entry.key);
            if (i < 0 || seen[i] || expected[i] === null || entry.value !== expected[i])
                throw Error("unexpected iterator entry at key index " + i);
            seen[i] = true;
            ++count;
            iterated += entry.value;
        }
        if (map.size() !== size || count !== size) throw Error("wrong map or iterator size");
        return [sum, map.size(), count, iterated];
    }
    function replace(i, value) {
        const old = value === null ? map.remove(keys[i]) : map.put(keys[i], value);
        if (old !== expected[i]) throw Error("wrong previous value at key index " + i);
        expected[i] = value;
    }
    for (let i = 0; i < keys.length; ++i) replace(i, i + 1);
    const states = [snapshot()];
    for (let i = 0; i < keys.length; i += 2) replace(i, i + 32);
    states.push(snapshot());
    for (let i = 0; i < keys.length; i += 3) replace(i, null);
    states.push(snapshot());
    map.clear();
    expected.fill(null);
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
