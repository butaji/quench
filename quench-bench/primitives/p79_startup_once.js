// OPS_PER_ITER=1
// Primitive (S15, short-lived program): the whole program is one pass. It builds the input text once with native
// Array.join, parses it once with JSON.parse, and sums it once, with no function called in a loop from JS. The
// picker keeps the interpreter for this run, and nothing should compile.
const n = +process.argv[process.argv.length - 1];
const text = "[" + Array(n).join("7,") + "7]";
const rows = JSON.parse(text);
console.log("p79_startup_once " + ((rows.length * 7 + rows.lastIndexOf(7)) | 0));
