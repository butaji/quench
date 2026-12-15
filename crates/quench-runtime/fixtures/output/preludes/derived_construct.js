function rep(f, n = 2000) { let r; for (let i = 0; i < n; i++) r = f(i); return r; }
function thrown(f) { try { f(); return "none"; } catch (e) { return e.constructor.name; } }
