// `x | 0` of a Number is ToInt32 for every binary64 (`staged::value::to_int32_total`): a fraction truncates, a value
// past int32 wraps modulo 2^32, one past 2^63 keeps its mantissa's low bits, and NaN and the infinities are 0. A hole
// of `new Array(n)` among int32s (`undefined`, NaN) sums to NaN and converts to 0.
var n = +process.argv[process.argv.length - 1];
function mix(s, x) { return (s * 31 + (x * n | 0)) | 0; }
var s = mix(mix(mix(mix(mix(0, 0.5), -1.5), 2147483648.5), -2147483649), 4294967297);
s = mix(mix(mix(mix(mix(mix(s, 1e20), -1e20), 9223372036854775808), 1.5e300), n / 0), -n / 0);
var a = new Array(4);
a[0] = 1; a[1] = n & 15; a[3] = 3;
var t = 0;
for (var k = 0; k < 4; k++) t = (t * 7 + ((a[k] + k) | 0)) | 0;
console.log("to_int32 " + s + " " + t);
