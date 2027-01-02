function make(){ return class Box { #method(){} static has(value){return #method in value;} }; }
const A=make(), B=make();
console.log(A.has(new A()), A.has(new B()));
