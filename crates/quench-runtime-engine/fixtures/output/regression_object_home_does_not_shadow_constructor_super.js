
            class Base { constructor() { this.value = 7; } method() { return this.value; } }
            class Plain extends Base { constructor() { var plain = {}; super(); print(this.value); } }
            try { new Plain(); } catch (e) { print(e.name); }
            class WithMethod extends Base { constructor() { var key = {toString() { return ''; }}; super(); print(this.value); print(key.toString() === ''); } }
            try { new WithMethod(); } catch (e) { print(e.name); }
            class Deletes extends Base {
              constructor() {
                var coercions = 0, reads = 0;
                var key = {toString() { coercions++; return ''; }};
                var check = () => { try { delete super[(reads++, key)]; } catch (e) { print(e instanceof ReferenceError); } print(reads); print(coercions); };
                check(); super(); check();
                Object.setPrototypeOf(Deletes.prototype, null); check();
                print(this.value);
              }
            }
            try { new Deletes(); } catch (e) { print(e.name); }
            class Nested extends Base {
              constructor() {
                var first = {__proto__: {value: 11}, method() { return super.value; }};
                var second = {__proto__: {value: 13}, get method() { return super.value; }};
                $262.gc(); print(first.method()); print(second.method);
                var arrow = () => super(); arrow();
                print(this.value); print(super.method());
                print(first.method()); print(second.method);
              }
            }
            try { new Nested(); } catch (e) { print(e.name); }
            
// expect: 7
// expect: 7
// expect: true
// expect: true
// expect: 0
// expect: 0
// expect: true
// expect: 1
// expect: 0
// expect: true
// expect: 2
// expect: 0
// expect: 7
// expect: 11
// expect: 13
// expect: 7
// expect: 7
// expect: 11
// expect: 13
