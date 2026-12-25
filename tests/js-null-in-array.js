let r = [null], a = null, f = () => 1, b = [f(), null];
if (r[0] !== null || a !== null || b[1] !== null) throw new Error("null in an array is null");
if (JSON.stringify(r) !== "[null]" || String([null][0]) !== "null") throw new Error("null prints as null");
if (1 in [2, , 1] || Object.keys([1, , 2]).join() !== "0,2") throw new Error("a hole is a hole");
console.log("null in an array ok");
