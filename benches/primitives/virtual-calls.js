// DeltaBlue, Richards: a method of 64 objects of four classes. One step: one call.
function A(a) { this.a = a; }
A.prototype.go = function(x) { return x + this.a; };

function B(a) { this.a = a; }
B.prototype.go = function(x) { return x - this.a; };

function C(a) { this.a = a; }
C.prototype.go = function(x) {
  var r = x * 3 % 1021;
  return r < 0 ? r + 1021 : r;
};

function D(a) { this.a = a; }
D.prototype.go = function(x) {
  var r = x % 7;
  this.a = r < 0 ? r + 7 : r;
  return x;
};

var objects = new Array(65);
for (var i = 1; i <= 64; i++) {
  var k = (i * 7 + Math.floor(i / 5)) % 4;
  objects[i] = k === 0 ? new A(i) : k === 1 ? new B(i) : k === 2 ? new C(i) : new D(i);
}

var rounds = Number(scriptArgs[1] || "0"), x = 1;
for (var r = 0; r < rounds; r++)
  for (var j = 1; j <= 64; j++) x = objects[j].go(x);
console.log(x);
