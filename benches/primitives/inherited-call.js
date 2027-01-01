function Base() {}
Base.prototype.step = function() { return this.link; };
function A(id) { this.id = id; }
A.prototype = new Base();
A.prototype.constructor = A;
function B(id) { this.id = id; }
B.prototype = new Base();
B.prototype.constructor = B;

var nodes = new Array(61);
for (var i = 0; i < 61; i++) nodes[i] = i % 2 === 0 ? new A(i + 1) : new B(i + 1);
for (var i = 0; i < 61; i++) nodes[i].link = nodes[(i + 17) % 61];

var p = nodes[0], rounds = Number(scriptArgs[1] || "0");
for (var r = 0; r < rounds; r++)
  for (var j = 0; j < 64; j++) p = p.step();
console.log(p.id);
