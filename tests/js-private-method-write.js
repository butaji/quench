let rhs = 0;
class C {
  #method() { return 7; }
  read() { return this.#method(); }
  write() { this.#method = (++rhs); }
  logicalWrite() { this.#method &&= (++rhs); }
  logicalSkip() { return this.#method ||= (++rhs); }
  compoundWrite() { this.#method += (++rhs); }
  increment() { this.#method++; }
}
const c = new C();
if (c.read() !== 7) throw Error('private method call');
if (typeof c.logicalSkip() !== 'function' || c.read() !== 7) throw Error('private method short-circuit');
let plain = false, logical = false, compound = false, increment = false;
try { c.write(); } catch (e) { plain = e instanceof TypeError; }
try { c.logicalWrite(); } catch (e) { logical = e instanceof TypeError; }
try { c.compoundWrite(); } catch (e) { compound = e instanceof TypeError; }
try { c.increment(); } catch (e) { increment = e instanceof TypeError; }
if (!plain || !logical || !compound || !increment || rhs !== 3) throw Error('private methods are read-only');
print(plain, logical, compound, increment, rhs);

let staticRhs = 0;
class S {
  static #method() { return 3; }
  static read() { return this.#method(); }
  static write() { this.#method = ++staticRhs; }
  static logicalWrite() { this.#method &&= ++staticRhs; }
  static logicalSkip() { return this.#method ||= ++staticRhs; }
}
if (S.read() !== 3 || typeof S.logicalSkip() !== 'function') throw Error('static private method read');
let staticPlain = false, staticLogical = false;
try { S.write(); } catch (e) { staticPlain = e instanceof TypeError; }
try { S.logicalWrite(); } catch (e) { staticLogical = e instanceof TypeError; }
if (!staticPlain || !staticLogical || staticRhs !== 2) throw Error('static private method is read-only');
print(staticPlain, staticLogical, staticRhs);
