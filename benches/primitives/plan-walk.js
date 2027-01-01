// DeltaBlue: walk a plan, a list of constraints of two classes, and let each write one variable from another.
function Variable(x) { this.value = x; }
function Equal(a, b) { this.from = a; this.to = b; }
Equal.prototype.execute = function () { this.to.value = this.from.value; };
function Stay(a) { this.from = a; }
Stay.prototype.execute = function () { };
function Collection() { this.elms = new Array(); }
Collection.prototype.at = function (i) { return this.elms[i]; };
Collection.prototype.size = function () { return this.elms.length; };
Collection.prototype.add = function (e) { this.elms.push(e); };
function Plan() { this.v = new Collection(); }
Plan.prototype.size = function () { return this.v.size(); };
Plan.prototype.at = function (i) { return this.v.at(i); };
Plan.prototype.execute = function () {
  for (var i = 0; i < this.size(); i++) {
    var c = this.at(i);
    c.execute();
  }
};
function walk(rounds) {
  var p = new Plan(), first = new Variable(3), last = first, sum = 0;
  for (var i = 0; i < 100; i++) {
    var next = new Variable(i);
    p.v.add(new Equal(last, next));
    if (i % 10 == 0) p.v.add(new Stay(next));
    last = next;
  }
  for (var r = 0; r < rounds; r++) {
    first.value = r;
    p.execute();
    sum += last.value;
  }
  return sum;
}
console.log(walk(Number(scriptArgs[1] || "0")));
