// What only a waiting async function or a stopped generator holds is not final yet.
let live = true, early = 0;
const reg = new FinalizationRegistry(() => { if (live) early++; });
const churn = () => { let o = null; for (let i = 0; i < 60000; i++) o = { i, next: i % 100 ? o : null }; return o; };
async function waits() { const r = { k: 1 }; reg.register(r, 1); for (let j = 0; j < 6; j++) { churn(); await 0; } live = false; return r.k; }
function* stops() { const r = { k: 1 }; reg.register(r, 1); for (let j = 0; j < 6; j++) { churn(); yield 0; } live = false; return r.k; }
(async () => { await waits(); live = true; for (const x of stops()) await 0; print(early ? "bad" : "ok"); })();
