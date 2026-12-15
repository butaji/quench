const out = [];
const log = (...a) => out.push(a.map((x) => typeof x === "object" && x ? JSON.stringify(x) + ":" + Object.getPrototypeOf(x).constructor.name + ":" + Object.keys(x).join(",") : String(x)).join(" "));
function rep(f, n = 3000) { let r; for (let i = 0; i < n; i++) r = f(i); return r; }
