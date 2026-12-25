class A { constructor(x) { this.x = x; } get twice() { return this.x * 2; } }
const { twice } = new A(21);
if (twice !== 42 || eval("twice + 1") !== 43 || [3, 1, 2].sort().join() !== "1,2,3") throw new Error("wrong");
let seen = "";
Promise.resolve("job").then((v) => { seen = v; console.log(seen === "job" ? "aot js ok" : "wrong"); });
