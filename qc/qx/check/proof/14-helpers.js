function square(x) { return x * x; }
function norm(a, b) { return square(a) + square(b); }
function far(n) { return n < 1 ? 0 : norm(n, n + 1) + far(n - 1); }
console.log(far(50));
