// Richards: one held-bit boolean, with a proved nonnegative state range.
var count = Number(typeof scriptArgs === 'undefined' ? process.argv[2] : scriptArgs[1]);
function notHeld(state) {
  if (state < 0 || state > 7) return 0;
  return (state & 4) == 0 ? 1 : 0;
}
var sum = 0;
for (var i = 0; i < count; i++) sum += notHeld(i & 7);
console.log(sum);
