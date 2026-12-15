// prelude: derived_construct
// A parent constructor's exception reaches the derived constructor's handler with `this` still
// uninitialized, so a second `super(...)` binds it; uncaught, it reaches the `new`.
class PX { constructor(x) { if (x === 3) throw new Error("p" + x); this.x = x; } }
class DX extends PX { constructor(x) { super(x); this.s = "ok"; } }
class DY extends PX { constructor(x) { try { super(x); } catch (e) { super(0); this.e = e.message; } } }
const dx = rep((i) => { try { return new DX(i % 4).s; } catch (e) { return e.message; } });
print([dx, rep(() => new DX(1).s), JSON.stringify(rep((i) => new DY(i % 4)))].join(" "));
// expect: p3 ok {"x":0,"e":"p3"}
