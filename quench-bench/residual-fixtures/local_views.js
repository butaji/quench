// Two overlapping windows share a backing across loops. The first two
// words and the last word remain zero. A second allocation is independent.
const words = new Uint32Array(16);
const halves = new Int16Array(words.buffer, 8, 16);
const other = new Uint32Array(16);
for (let i = 0; i < 16; i++) {
    halves[i] = i * 17 - 3.5;
    other[i] = i;
}
let sum = 0;
for (let i = 15; i >= 0; i--) {
    sum += words[i] + other[i];
}
console.log(sum);
console.log(words[0]);
console.log(words[15]);
