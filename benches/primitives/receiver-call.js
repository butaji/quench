// DeltaBlue, Richards and RayTrace: one method call on a stable receiver.
function Step(bias) { this.bias = bias; }
Step.prototype.next = function(x, j) {
  return (x * 33 + this.bias + j) % 1000003;
};

function run(rounds) {
  var step = new Step(17), x = 1;
  for (var r = 0; r < rounds; r++)
    for (var j = 0; j < 64; j++) x = step.next(x, j);
  return x;
}

console.log(run(Number(scriptArgs[1] || "0")));
