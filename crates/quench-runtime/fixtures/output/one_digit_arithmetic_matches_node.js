// prelude: bigint_table
// Zero, signs and truncation: a quotient rounds toward zero, a remainder takes the dividend's
// sign, and a zero divisor throws RangeError.
table([[0n, 0n], [7n, 0n], [0n, 5n], [7n, 2n], [-7n, 2n], [7n, -2n], [-7n, -2n], [2n, 7n], [-2n, 7n], [5n, -5n], [-5n, 5n], [1000000007n, 3000000000n], [3000000000n, 1000000007n]], ["+", "-", "*", "/", "%"]);
// expect: 0 0 0 0 0 RangeError RangeError
// expect: 7 0 7 7 0 RangeError RangeError
// expect: 0 5 5 -5 0 0 0
// expect: 7 2 9 5 14 3 1
// expect: -7 2 -5 -9 -14 -3 -1
// expect: 7 -2 5 9 -14 -3 1
// expect: -7 -2 -9 -5 14 3 -1
// expect: 2 7 9 -5 14 0 2
// expect: -2 7 5 -9 -14 0 -2
// expect: 5 -5 0 10 -25 -1 0
// expect: -5 5 0 -10 -25 -1 0
// expect: 1000000007 3000000000 4000000007 -1999999993 3000000021000000000 0 1000000007
// expect: 3000000000 1000000007 4000000007 1999999993 3000000021000000000 2 999999986
