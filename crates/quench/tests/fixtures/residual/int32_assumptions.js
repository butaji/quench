// Arithmetic of int32 array elements an array that may hold holes keeps (checked present), integers past int32 stored
// into a growing array of int32s (held, checked), and products past int32 a program means (kept binary64).
var n = 6 + (process.argv.length > 2 ? 1 : 0);
var digits = [];
for (var i = 0; i < n; i++) digits[i] = (i * 40503) & 0xfffffff;
digits[n + 2] = 5;
var sum = 0;
for (var i = 0; i < n; i++) sum = sum + digits[i];
for (var i = 0; i < n; i++) ++digits[i];
var carries = [];
for (var i = 0; i < n; i++) { var c = (digits[i] >> 14) * (digits[i] >> 14) + (digits[i] & 0x3fff); carries.push(c); }
var wide = digits[n - 1] * (1 << 24);
var inverse = (digits[3] * 0xfff1) % 0x10000000;
console.log(sum, digits[n - 1] + 0, carries[n - 1] + 0, wide, inverse);
