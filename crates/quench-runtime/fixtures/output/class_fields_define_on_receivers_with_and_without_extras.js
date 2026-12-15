// A field's cached define skips receivers whose extras hold boxed-primitive, stack or error
// data; plain receivers, subclasses of builtins and return-overridden objects all define
// their fields (never set them), in order.
let setterCalls = 0;
class Base { set a(v) { setterCalls++; } }
class F extends Base { a = 1; b = 2; c = this.a + this.b; d = 4; }
class E1 extends Error { code = 'E1'; extra = this.message.length; x = 1; y = 2; }
class N1 extends Number { tag = 't'; a = 1; b = 2; c = 3; }
class Ret { constructor(o) { return o; } }
class R1 extends Ret { a = 1; b = 2; c = 3; }
const out = [];
for (let i = 0; i < 4; i++) {
  const f = new F(), e = new E1('boom'), n = new N1(5), r = {}; new R1(r);
  if (i === 3) out.push(JSON.stringify(f), setterCalls, e.code, e.extra, typeof e.stack, n.tag, n.c, +n, JSON.stringify(r));
}
print(out.join(','));
// expect: {"a":1,"b":2,"c":3,"d":4},0,E1,4,string,t,3,5,{"a":1,"b":2,"c":3}
