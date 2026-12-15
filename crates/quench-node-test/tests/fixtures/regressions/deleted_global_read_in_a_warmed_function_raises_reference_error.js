globalThis.LateGlobal = 1;
function read() { try { return LateGlobal; } catch (error) { return error.name; } }
for (let i = 0; i < 20; i++) read();
delete globalThis.LateGlobal;
console.log(String(read()));
