// An index argument that resizes the buffer: the search still ends at the length from before.
const grown = new ArrayBuffer(4, { maxByteLength: 8 }), bytes = new Uint8Array(grown).fill(1), open = new Uint8Array(grown);
const grow = { valueOf() { grown.resize(6); return 0; } };
if (open.indexOf(0, grow) !== -1) throw new Error("indexOf read what came later");
grown.resize(4);
if (open.includes(0, grow)) throw new Error("includes read what came later");
// The message of a refused length doesn't ask the program's object again.
const calls = [];
try { new ArrayBuffer(8).transferToImmutable({ valueOf() { calls.push("valueOf"); return -1; }, toString() { calls.push("toString"); return "1"; } }); } catch (e) { calls.push(e.name); }
const refused = f => { try { f({ valueOf() { calls.push("valueOf"); return -1; }, toString() { calls.push("toString"); return "1"; } }); } catch (e) { calls.push(e.name); } };
refused(n => "x".repeat(n)); refused(n => String.fromCodePoint(n));
if (calls.join() !== "valueOf,RangeError,valueOf,RangeError,valueOf,RangeError") throw new Error("asked: " + calls);
console.log("js typed asked ok");
