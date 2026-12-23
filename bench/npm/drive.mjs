// Prints "ready", then the time of PASSES passes and the result, which must be the same in every engine and pass.
export async function drive(run) {
    const passes = globalThis.PASSES ?? 1;
    let want;
    if (passes === 0) { console.log("ready"); return; }
    want = await run();
    const start = Date.now();
    for (let i = 1; i < passes; i++) { const got = await run(); if (got !== want) throw Error(`pass ${i}: ${got}, not ${want}`); }
    console.log(JSON.stringify({ms: Date.now() - start, passes: passes - 1, result: want}));
}
