// The words a program was started with are one array: every read of globalThis.arguments gives the same one.
if (globalThis.arguments !== globalThis.arguments) throw new Error("another array at the second read");
if (!Array.isArray(globalThis.arguments)) throw new Error("not an array");
console.log("js host arguments ok");
