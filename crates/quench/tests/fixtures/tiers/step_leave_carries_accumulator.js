// `g`'s compiled comparison converts the array operand (`toString`), whose guest run makes the lane's
// activations frames, so the code leaves into the lane after the step. The record after the
// comparison reads the step's result as the carried accumulator.
function id(v) { return v; }
function g(a) { let c = a > -2; let n = +c; id(1); return c; }
let wrong = 0;
for (let i = 0; i < 2500; i++) if (g([i, i + 1]) !== false) wrong++;
console.log(wrong);
