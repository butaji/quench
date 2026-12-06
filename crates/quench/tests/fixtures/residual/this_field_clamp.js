// A guarded `--this.t` reads the field the comparison bounded, so the count never falls below 0 and indexes an array.
function Digits() { this.array = []; this.t = 0; }
Digits.prototype.clamp = function () { while (this.t > 0 && this.array[this.t - 1] == 0) --this.t; };
var d = new Digits();
var n = process.argv.length > 2 ? 6 : 5;
for (var i = 0; i < n; i++) d.array[d.t++] = i < 3 ? i + 1 : 0;
d.clamp();
d.array[d.t + 1] = 7;
console.log(d.t, d.array.length, d.array[d.t + 1] | 0);
