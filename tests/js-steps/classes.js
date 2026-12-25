class Shape {
  #n;
  constructor(n) { this.#n = n; }
  get size() { return this.#n; }
  area() { return this.#n * this.#n; }
}
class Box extends Shape {
  area() { return super.area() + 0.5; }
}
const adders = [];
for (let i = 0; i < 3; i++) adders.push((x) => x + i);
console.log(new Box(3).area(), new Box(4).size, adders.map((f) => f(10)).join());
