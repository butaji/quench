function check(a, b, expected) {
  if ((a == b) !== expected || (b == a) !== expected ||
      (a != b) === expected || (b != a) === expected) {
    throw new Error("incorrect loose equality");
  }
}
check(7, 7, true);
check(7, 8, false);
check(0, -0, true);
check(1, 1.5, false);
check(1.5, 1.5, true);
check(NaN, NaN, false);
check(NaN, 0, false);
check(Infinity, Infinity, true);
check(1, true, true);
check(0, null, false);
check(0, undefined, false);
check(7, "7", true);
check(1.5, "1.5", true);
check(7, 7n, true);
check(7.5, 7n, false);

let calls = 0;
const box = {valueOf() { calls++; return 7; }};
check(7, box, true);
check(7.5, box, false);
check(box, box, true);
check(box, {}, false);
if (calls !== 8) throw new Error("wrong number of coercions");
console.log("loose equality ok");
