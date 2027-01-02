globalThis.nothing = undefined; if (nothing) {} (() => { console.log(typeof nothing, nothing); })();
try { never; } catch (e) { console.log(e.name); }
