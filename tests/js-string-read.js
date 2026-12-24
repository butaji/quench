let rope = "α";
for (let i = 0; i < 64; i++) rope += "a";
rope += "😀";
const original = "α" + "a".repeat(64) + "😀";
let calls = 0;
Object.defineProperty(String.prototype, "echoValue", {
  configurable: true,
  get() { "use strict"; calls++; return this; }
});
const key = "echoValue";
if (rope[key] !== original || calls !== 1) throw Error("joined getter");
if (rope.length !== 67 || rope["length"] !== 67) throw Error("UTF-16 length");
if (rope[65] !== "\ud83d" || rope[66] !== "\ude00") throw Error("UTF-16 index");
Object.defineProperty(String.prototype, "67", {
  configurable: true,
  get() { "use strict"; calls++; return this; }
});
if (rope[67] !== original || calls !== 2) throw Error("inherited index");
if (rope[68] !== undefined || "ok".echoValue !== "ok") throw Error("primitive");
delete String.prototype.echoValue;
delete String.prototype[67];
console.log("primitive reads ok");
