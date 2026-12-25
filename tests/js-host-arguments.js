// A program finds its arguments in process.argv: like Node, there is no global named arguments.
if ("arguments" in globalThis) throw new Error("a global named arguments");
if (!Array.isArray(process.argv)) throw new Error("no process.argv");
// A slice into the same buffer, a little further on, writes byte by byte: what it wrote is read again.
const all = new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]);
const from = new Uint8Array(all.buffer, 0, 6);
from.constructor = { [Symbol.species]: function (n) { return new Uint8Array(all.buffer, 2, n); } };
from.slice(0);
if (all.join() !== "1,2,1,2,1,2,1,2") throw new Error("a slice onward in one buffer: " + all);
console.log("js host arguments ok");
