
            class Base { get answer() { return 42; } }
            class Derived extends Base {}
            print(Object.getPrototypeOf(Derived) === Base);
            print(Object.getPrototypeOf(Derived.prototype) === Base.prototype);
            print(new Derived().answer);
            class Explicit extends Base {
                constructor() {
                    super();
                    print(this === (() => this)());
                    print(this === eval('this'));
                    print((() => { eval(''); return () => super.answer; })()());
                }
            }
            new Explicit();
            class ArityBase { constructor(a, b) { this.args = [a, b]; } }
            class ArityDerived extends ArityBase {}
            class ExplicitRest extends ArityBase { constructor(...args) { super(...args); } }
            const NullDerived = class extends null {};
            print(JSON.stringify([Derived.length, ArityBase.length, ArityDerived.length, ExplicitRest.length, NullDerived.length]));
            print(JSON.stringify(new ArityDerived(1, 2).args));
            print(JSON.stringify(Object.getOwnPropertyDescriptor(ArityDerived, 'length')));
            
// expect: true
// expect: true
// expect: 42
// expect: true
// expect: true
// expect: 42
// expect: [0,2,0,0,0]
// expect: [1,2]
// expect: {"value":0,"writable":false,"enumerable":false,"configurable":true}
