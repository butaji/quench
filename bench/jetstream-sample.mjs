// Run the pinned synchronous driver loop in a standalone no-JIT process.
// node bench/jetstream-sample.mjs REPO richards probe > /tmp/richards.js
// Run that file with the target shell. Only full runs can be scored with
// node bench/jetstream-sample.mjs REPO richards score < samples.json
import {readFileSync} from "node:fs";
import {plans, source} from "./jetstream-suite.mjs";
const mode = process.argv[4] ?? "full";
if (!["probe", "full", "score"].includes(mode)) throw Error("Expected probe, full or score");
const plan = plans.find(p => p.name === process.argv[3]);
if (!plan || plan.constructor.name !== "DefaultBenchmark" || plan.preloadEntries?.length || plan.prerunCode)
    throw Error("Expected a synchronous default workload without preloads or setup");
if (mode === "score") {
    const times = JSON.parse(readFileSync(0, "utf8"));
    if (!Array.isArray(times) || times.length !== plan.iterations || !times.every(t => Number.isFinite(t) && t >= 1))
        throw Error("incomplete iteration results");
    plan.processResults(times);
    console.log(plan.score);
} else {
    console.log("const reportSample = typeof print === 'function' ? print : x => console.log(x);");
    const driver = source("JetStreamDriver.js").toString();
    if (plan.preIterationCode.includes("__resetSeed")) {
        const random = driver.match(/addDeterministicRandom\(\) \{\s*this.add\(`([\s\S]*?)`\);/);
        if (!random) throw Error("missing random setup");
        console.log(random[1]);
    }
    for (const file of plan.files) console.log(source(file).toString() + "\n;");
    // Report readiness after construction and results after validation.
    // Use one clock across all shells.
    let code = plan.runnerCode
        .replace("const results = [];", 'const results = []; reportSample("READY " + Date.now());')
        .replaceAll("performance.now()", "Date.now()")
        .replace(/const iterationStartMark = performance.mark.*?;/, "")
        .replace(/performance.measure.*?;/, "")
        .replace("top.currentResolve(results);", 'reportSample(JSON.stringify(results));');
    if (mode === "probe") {
        code = code.replace(`i < ${plan.iterations};`, "i < 1;")
            .replace(`validate?.(${plan.iterations})`, "validate?.(1)");
    }
    if (!code.includes('reportSample("READY ') || !code.includes("reportSample(JSON.stringify(results))")
        || (mode === "probe" && !code.includes("i < 1;")))
        throw Error("Unexpected pinned driver loop");
    console.log(code);
}
