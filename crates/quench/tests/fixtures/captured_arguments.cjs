// `arguments.length` of a function whose activation a closure captures, entered past the lane warm-up with no
// arguments: the binding its lane window never bound reads the values the frame keeps.
function run(name, count, body, check) {
  var result;
  for (var i = 0; i < count; i++) result = body();
  return check(result) ? result : -1;
}
var bench = function () {
  var list = null;
  for (var i = arguments.length - 1; i >= 0; i--) list = { car: arguments[i], cdr: list };
  var k = list === null ? 7 : list.car;
  return run("t", 1, function () { return k * 2; }, function (r) { return r > 0; });
};
var sum = 0;
for (var n = 0; n < 200; n++) sum += bench();
console.log(sum);
