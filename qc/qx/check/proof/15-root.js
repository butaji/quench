function root(x, n) { return n < 1 ? x : root(0.5 * (x + 2 / x), n - 1); }
console.log(root(1, 30));
