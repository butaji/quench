function zero(n) { return n === 0 ? 0 : one(n - 1); }
function one(n) { return n === 0 ? 1 : two(n - 1); }
function two(n) { return n === 0 ? 2 : zero(n - 1); }
console.log(zero(10000));
