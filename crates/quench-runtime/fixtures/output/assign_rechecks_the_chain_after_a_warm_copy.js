// forms: Unspecialized
var src = { assignKey: 7 }, seen = 0;
function copy() { return Object.assign({}, src); }
for (var i = 0; i < 64; ++i) copy();
print(copy().assignKey);
Object.defineProperty(Object.prototype, "assignKey", {
  configurable: true, set: function (x) { seen += x; }
});
var intercepted = copy();
print(seen);
print(intercepted.hasOwnProperty("assignKey"));
delete Object.prototype.assignKey;
src.assignKey = "again";
print(copy().assignKey);
// expect: 7
// expect: 7
// expect: false
// expect: again
