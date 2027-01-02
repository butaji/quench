// Empty and explicit base constructors are strict. Their caller need not be.
class Empty {} class Box { constructor(value) { this.value = value; } }
let empty = new Empty(), box = new Box(empty);
console.log(empty instanceof Empty, box instanceof Box, box.value === empty);
console.log(empty.constructor === Empty, Empty.prototype.constructor === Empty, Empty.length, Box.length);
class Strict { constructor() { classStrictMissing = 1; } }
try { new Strict(); } catch (error) { console.log(error.name); }
classOuterSloppy = true;
console.log(classOuterSloppy);

// An ordinary invocation is invalid even with a genuine instance as receiver.
var owner = { C: Empty }, alias = Empty;
try { owner.C(); } catch (e) { console.log("object", e.name); }
try { alias(); } catch (e) { console.log("alias", e.name); }
try { Empty.call(empty); } catch (e) { console.log("existing", e.name); }
try { Empty.apply(null, []); } catch (e) { console.log("apply", e.name); }
function ordinary(x) { return x + 1; }
console.log(ordinary.call(null, 4), ordinary.apply(null, [4]));

// Argument expressions run before the check, initializers after.
let effects = 0;
class Guarded { constructor(value = (effects += 100)) { this.value = value; } }
try { Guarded(effects++); } catch (e) { console.log(e.name, effects); }
try { Guarded(); } catch (e) { console.log(e.name, effects); }
let nested = new Box(new Guarded());
console.log(nested.value.value);
try { Guarded.call(nested.value); } catch (e) { console.log(e.name, effects); }

// Packed arguments still pass the hidden receiver.
class Many { constructor(x,b,c,d,e,f,g,h,i,j) { this.x = x; this.count = arguments.length; } }
var m = new Many(42,1,2,3,4,5,6,7,8,9);
console.log(m.x, m.count);

function local(n) { class Local { constructor(value = n) { this.x = value; } } return new Local(); }
console.log(local(4).x, typeof Local);
{ class Inner {} console.log(new Inner() instanceof Inner); }
console.log(typeof Inner);

// Prototype methods receive the dynamic receiver and cannot be used with new.
class WithMethod { value() { return 7; } read() { return this.value(); } }
let methods = new WithMethod();
console.log(methods.read(),methods.value.length,typeof methods.value.prototype);
try { new methods.value(); } catch (e) { console.log(e.name); }
let Shadow = 42;
let A = class Shadow { constructor(v) { this.v=v; this.self=Shadow; } getSelf(){ return Shadow; } reject(){ Shadow=null; } };
let a = new A(8);
console.log(a.v,Shadow,a.self===A,a.getSelf()===A);
try { a.reject(); } catch(e) { console.log(e.name); }
let B = class { add(n=4) { return n+1; } };
console.log(new B().add());
let C = class Hidden { kind() { return Hidden; } };
console.log(new C().kind()===C, typeof Hidden);
class Mutable { self() { return Mutable; } }
let old = Mutable;
Mutable = 1;
console.log(new old().self()===old, Mutable);
function make(seed) { return class Local { constructor(v = Local) {this.v=v;} read(){return seed+this.extra;} }; }
let Maker = make(2), instance = new Maker();
instance.extra = 3;
console.log(instance.v===Maker,instance.read(),typeof Local);
let Other = class { constructor(value){ this.value=value;} first(){return this.value;} second(){return this.first()+1;} };
let other = new Other(10);
console.log(other.first(),other.second(),other.first.call({value:11}));
try { console.log(typeof Hoist); } catch(err){ console.log(err.name); } class Hoist {}
