console.log(1);
var receiver = { length: 2 };
Array.prototype.push.call(receiver, 4, 5);
console.log(receiver.length, receiver[2], receiver[3]);

// A function in a list: what its call gives it, what it has caught, and what depends on the way.
function calledInLists() {
  var n = scriptArgs.length, more = n > 1;
  var list = [function() { return n; }, function(x) { return x + this.length; }];
  var a = {name: "a", f: function() { return "f" + this.name; }, g: function() { return "g" + this.name; }}, b = {name: "b"};
  console.log(list[0](), list[1](4), list[more ? 0 : 1](7));
  console.log(a[more ? "f" : "g"](), a[more ? "g" : "f"]());
  for (var i = 0, key = "f"; i < 2; i++) { console.log(a[key]()); key = "g"; }
  var f = a.f, to = a;
  if (!more) to = b;
  console.log(f.call(to, 1), f.apply(to, [n]));
}
calledInLists();
function pickGiven(x, y) { return arguments[scriptArgs.length > 1 ? 1 : 0]; }
function pickAt(k) { return arguments[k]; }
console.log(pickGiven(1, 2), pickAt(scriptArgs.length, 5, 6));
function sumGiven(x, y) { return x + y + arguments.length; }
console.log(sumGiven.apply(null, [scriptArgs.length, 2]));
