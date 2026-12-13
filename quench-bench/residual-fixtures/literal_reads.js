// Elements of constant literals read at an index the build fixes: each element keeps its own form, an int32 or a
// binary64, in every tier that runs the residual (default and --u-jit run it whole) and in the image.
function reads(k) {
  var lit = [7, 5, 2];
  var mixed = [1.5, 5, 2];
  return lit[0] * 100 + lit[2] * 10 + mixed[0] + k;
}
console.log("literal_reads " + reads(+process.argv[process.argv.length - 1]));
