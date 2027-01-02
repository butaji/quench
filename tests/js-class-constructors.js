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
