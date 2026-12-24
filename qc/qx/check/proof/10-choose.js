function choose(n, k) { return k === 0 ? 1 : k === n ? 1 : choose(n - 1, k - 1) + choose(n - 1, k); }
console.log(choose(14, 6));
