function make() {
  return class Box {
    #method() { return 17; }
    read(other) { return other.#method(); }
  };
}
const A = make(), B = make(), a = new A(), b = new B();
console.log(a.read(a));
let wrong = false;
try { a.read(b); } catch (error) { wrong = error instanceof TypeError; }
console.log(wrong);
