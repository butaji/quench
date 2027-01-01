// DeltaBlue Planner.addPropagate and removePropagateFrom over a chain of 30 variables joined by 29 Equal constraints.
// One step is one item taken from a work list with removeFirst: a constraint in addPropagate, a variable in removePropagateFrom; 59 steps per round.
function OrderedCollection() {
  this.elms = new Array();
}
OrderedCollection.prototype.add = function (elm) { this.elms.push(elm); };
OrderedCollection.prototype.at = function (index) { return this.elms[index]; };
OrderedCollection.prototype.size = function () { return this.elms.length; };
OrderedCollection.prototype.removeFirst = function () { return this.elms.pop(); };

function Variable(value) {
  this.value = value;
  this.constraints = new OrderedCollection();
  this.determinedBy = null;
  this.mark = 0;
  this.walkStrength = 6;
  this.stay = true;
}
Variable.prototype.addConstraint = function (c) { this.constraints.add(c); };

function Equal(strength, v1, v2) {
  this.strength = strength;
  this.v1 = v1;
  this.v2 = v2;
  this.direction = 1;
}
Equal.prototype.isSatisfied = function () { return this.direction != 0; };
Equal.prototype.input = function () { return this.direction == 1 ? this.v1 : this.v2; };
Equal.prototype.output = function () { return this.direction == 1 ? this.v2 : this.v1; };
Equal.prototype.execute = function () { this.output().value = this.input().value + 1; };
Equal.prototype.recalculate = function () {
  var ihn = this.input(), out = this.output();
  out.walkStrength = this.strength > ihn.walkStrength ? this.strength : ihn.walkStrength;
  out.stay = ihn.stay;
  if (out.stay) this.execute();
};

function Planner() {
  this.markCount = 0;
}
Planner.prototype.newMark = function () { return ++this.markCount; };
Planner.prototype.addConstraintsConsumingTo = function (v, coll) {
  var determining = v.determinedBy;
  var cc = v.constraints;
  for (var i = 0; i < cc.size(); i++) {
    var c = cc.at(i);
    if (c != determining && c.isSatisfied()) coll.add(c);
  }
};
Planner.prototype.addPropagate = function (c, mark) {
  var todo = new OrderedCollection();
  todo.add(c);
  while (todo.size() > 0) {
    var d = todo.removeFirst();
    if (d.output().mark == mark) return false;
    d.recalculate();
    this.addConstraintsConsumingTo(d.output(), todo);
  }
  return true;
};
Planner.prototype.removePropagateFrom = function (out) {
  out.determinedBy = null;
  out.walkStrength = 6;
  out.stay = true;
  var unsatisfied = new OrderedCollection();
  var todo = new OrderedCollection();
  todo.add(out);
  while (todo.size() > 0) {
    var v = todo.removeFirst();
    for (var i = 0; i < v.constraints.size(); i++) {
      var c = v.constraints.at(i);
      if (!c.isSatisfied()) unsatisfied.add(c);
    }
    var determining = v.determinedBy;
    for (var j = 0; j < v.constraints.size(); j++) {
      var next = v.constraints.at(j);
      if (next != determining && next.isSatisfied()) {
        next.recalculate();
        todo.add(next.output());
      }
    }
  }
  return unsatisfied;
};

function walk(rounds) {
  var planner = new Planner();
  var vars = [];
  for (var i = 0; i < 30; i++) vars.push(new Variable(0));
  var cons = [];
  for (var j = 0; j < 29; j++) {
    var c = new Equal(1, vars[j], vars[j + 1]);
    cons.push(c);
    vars[j].addConstraint(c);
    vars[j + 1].addConstraint(c);
    vars[j + 1].determinedBy = c;
  }
  var first = vars[0], last = vars[29], sum = 0;
  for (var r = 0; r < rounds; r++) {
    first.value = r;
    var mark = planner.newMark();
    planner.removePropagateFrom(first);
    planner.addPropagate(cons[0], mark);
    sum += last.value;
  }
  return Math.floor(sum);
}
console.log(walk(+scriptArgs[1]));
