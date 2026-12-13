// Constructor plans must publish private fields together, even on a miss.
class Pair {
  #left = 0;
  #right = 1;
  constructor(left, right) {
    this.#left = left;
    this.#right = right;
  }
  sum() {
    return this.#left + this.#right;
  }
}
class Child extends Pair {}
function exercise(PairType, values) {
  const pair = new PairType(values.length, values[0]);
  values[0] = pair.sum();
  return values[0] + values.length;
}
let sum = 0;
for (let i = 0; i < 2000; i++) {
  const values = Array(i % 24).fill(i);
  values[0] = i + (i % 2) / 2;
  if (i % 5 === 0) values.extra = i;
  if (i % 7 === 0) Object.freeze(values);
  sum += exercise(i % 2 ? Pair : Child, values);
}
console.log(sum);
