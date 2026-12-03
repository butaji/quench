// A method that calls its parent's through the parent's prototype (`Parent.prototype.m.call(this)`).
function Base(v) { this.v = v; }
Base.prototype.score = function () { return this.v + 1; };
function Child(v) { Base.call(this, v); }
Child.prototype.score = function () { return Base.prototype.score.call(this) * 10; };
const n = +process.argv[process.argv.length - 1];
function run() {
  var s = 0;
  for (var i = 0; i < n; i++) s += new Child(i).score() + new Base(i).score();
  return s;
}
console.log(run());
