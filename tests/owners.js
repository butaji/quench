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
