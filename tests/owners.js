// Property lookup follows a function's home. The receiver stays the function.
function Box() { this.x = 42; }
Box.x = 17;
Box.read = function() { return this.x; };
Box.prototype.read = function() { return this.x; };
const boxes = [Box];
const alias = boxes[scriptArgs.length - 1];
console.log(alias.read());

function throughPush() {
  const list = [];
  list.push(Box);
  const C = list[0];
  console.log(new C().read());
}
function throughJoin() {
  const list = [Box];
  list.push(1);
  const C = list[0];
  console.log(new C().read());
}
function throughArgs() {
  const C = arguments[0];
  console.log(arguments.length, new C().read());
}
throughPush();
throughJoin();
throughArgs(Box);

// A method can escape as a value before a library callback or an indirect call uses it.
var upper = "abc".toUpperCase;
var methods = [upper, "abc".toLowerCase];
console.log(typeof upper, upper === "def".toUpperCase);
console.log(methods[scriptArgs.length - 1].apply("AbC", []));
console.log("abc".slice.call("abcd", 1, 3));
console.log("a05b".replace(/05/, Number));
