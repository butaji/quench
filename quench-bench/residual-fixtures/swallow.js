// A catch that swallows the TypeError of a null field read and goes on: the read tests its object and goes
// to its own handler where it is null (`Emitter::own_fault`).
function Box(value) { this.value = value; }
function read(box) {
  try {
    return box.value;
  } catch (e) {
    return -1;
  }
}
const n = +process.argv[process.argv.length - 1];
let sum = 0;
for (let i = 0; i < n; i = (i + 1) | 0) sum = (sum + read((i & 3) == 0 ? null : new Box(i))) | 0;
console.log("swallow", sum);
