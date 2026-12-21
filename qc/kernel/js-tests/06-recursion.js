// => 610 3628800\ntrue true false
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
function fact(n) { if (n <= 1) return 1; return n * fact(n - 1); } print(fib(15), fact(10));
function isEven(n) { return n === 0 ? true : isOdd(n - 1); } function isOdd(n) { return n === 0 ? false : isEven(n - 1); }
print(isEven(10), isOdd(7), isEven(3));
