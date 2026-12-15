// prelude: bigint_table
// NumberToBigInt of safe integers, wider integers and non-integers (RangeError), string and
// boolean conversions, `-0n`, mixed equality and relations, and loops that mix the paths.
const conv = (f) => { try { const v = f(); return typeof v + ":" + String(v); } catch (e) { return e.constructor.name + ":" + e.message; } };
print([() => BigInt(2 ** 53 - 1), () => BigInt(-(2 ** 53 - 1)), () => BigInt(2 ** 53), () => BigInt(-(2 ** 53)), () => BigInt(2 ** 64), () => BigInt(1e21), () => BigInt(-0), () => BigInt(0), () => BigInt(-1), () => BigInt(4294967296), () => BigInt(1.5), () => BigInt(-0.5), () => BigInt(NaN), () => BigInt(Infinity), () => BigInt(-Infinity), () => BigInt("12"), () => BigInt(" -0x10 "), () => BigInt(true), () => BigInt(false), () => BigInt(Number.MAX_VALUE) % 1000n, () => BigInt(5e-324)].map(conv).join(" | "));
print([-0n === 0n, Object.is(-0n, 0n), String(-0n), String(0n * -1n), String(-5n % 5n), String(-1n / 2n), Object.is(-1n / 2n, 0n), 1n == 1, 2n > 1, 1n === 1, typeof 1n, typeof (1n + 2n), 2n ** 64n == 18446744073709551616, BigInt(2 ** 53) == 2 ** 53, -3n < -2n, (m64 - 1n) > (m63), -(m64) < -(m64 - 1n)].join(" "));
let s = 0n; for (let i = 0; i < 3000; i++) s = (s * 3n + BigInt(i) - 1n) % 1000000007n; print(String(s));
let t = 1n; for (let i = 0; i < 3000; i++) t = t * -3n % (m64 + 13n); print(String(t));
// expect: bigint:9007199254740991 | bigint:-9007199254740991 | bigint:9007199254740992 | bigint:-9007199254740992 | bigint:18446744073709551616 | bigint:1000000000000000000000 | bigint:0 | bigint:0 | bigint:-1 | bigint:4294967296 | RangeError:The number 1.5 cannot be converted to a BigInt because it is not an integer | RangeError:The number -0.5 cannot be converted to a BigInt because it is not an integer | RangeError:The number NaN cannot be converted to a BigInt because it is not an integer | RangeError:The number Infinity cannot be converted to a BigInt because it is not an integer | RangeError:The number -Infinity cannot be converted to a BigInt because it is not an integer | bigint:12 | SyntaxError:Cannot convert  -0x10  to a BigInt | bigint:1 | bigint:0 | bigint:368 | RangeError:The number 5e-324 cannot be converted to a BigInt because it is not an integer
// expect: true true 0 0 0 0 true true true false bigint bigint true true true true true
// expect: -645418774
// expect: 3785700625493088643
