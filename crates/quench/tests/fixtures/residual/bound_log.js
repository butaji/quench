// The V8-v7 runner's printer: `console.log` bound to its console, called detached.
const print = typeof console !== "undefined" && typeof console.log === "function" ? console.log.bind(console) : print;
var scale = process.argv.length > 2 ? 3 : 2;
print("Score: " + scale * 21);
print("ok", scale);
