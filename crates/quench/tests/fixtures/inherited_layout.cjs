"use strict";

class Parent {
  method() { return 13; }
}
class Child extends Parent {}
const instance = Object.create(Child.prototype);
function read(object) { return object.method; }

function sample() {
  for (let i = 0; i < 4; i++) {
    const method = read(instance);
    console.log(method === undefined ? "absent" : method());
  }
}

sample();
Parent.prototype.method = () => 19;
sample();
delete Parent.prototype.method;
sample();
