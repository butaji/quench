// A handler must restore exactly the scope chain at its own entry.
function run(object, leave) {
  let total = 0;
  for (let i = 0; i < 48; ++i) {
    try {
      with (object) {
        try {
          throw x + i;
        } catch (value) {
          if (leave) throw value;
          total += value + x;
        }
      }
    } catch (value) {
      total += value;
      if (typeof x !== "undefined") throw Error("leaked with binding");
    }
  }
  return total;
}
for (const leave of [false, true]) {
  let result = 0;
  for (let i = 0; i < 256; ++i) result += run({ x: 5 }, leave);
  console.log(result);
}
