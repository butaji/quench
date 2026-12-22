// Regression coverage for function call-frame layout and binding order.
function assert(ok, message) {
  if (!ok) throw new Error(message);
}

function ordinary(a, b) {
  return this.base + a + b;
}
assert(ordinary.call({ base: 10 }, 2, 3) === 15, "ordinary call and this binding");

function targetProbe() {
  const arrow = () => new.target;
  return arrow();
}
assert(targetProbe() === undefined, "ordinary call has no new.target");
assert(new targetProbe() === targetProbe, "arrow inherits new.target");

function defaults(a = 4, b = a + 3) {
  return [a, b];
}
const defaultValues = defaults();
assert(defaultValues[0] === 4 && defaultValues[1] === 7, "default parameter ordering");

function evalProbe(a) {
  return eval("a + 1");
}
assert(evalProbe(8) === 9, "direct eval sees parameter frame");
function evalTarget() {
  return eval("new.target");
}
assert(new evalTarget() === evalTarget, "direct eval sees new.target");

function mapped(a) {
  arguments[0] = 17;
  return a;
}
assert(mapped(2) === 17, "mapped arguments update parameter");

class Parent {
  value() { return this.n + 2; }
}
class Child extends Parent {
  value() { return super.value() + 3; }
  evalValue() { return eval("super.value()"); }
}
const child = new Child();
child.n = 0;
assert(child.value() === 5, "super method has home object and this");
assert(child.evalValue() === 2, "direct eval sees method home object and this");

function labeledBreak() {
  let count = 0;
  outer: for (let i = 0; i < 3; i++) {
    for (let j = 0; j < 3; j++) {
      count++;
      break outer;
    }
  }
  return count;
}
assert(labeledBreak() === 1, "labeled break exits nested loops");

function labeledContinue() {
  let count = 0;
  outer: for (let i = 0; i < 3; i++) {
    for (let j = 0; j < 3; j++) {
      count++;
      continue outer;
    }
  }
  return count;
}
assert(labeledContinue() === 3, "labeled continue resumes outer loop");
