
            var Derived = class {
                #value = 43;
                field = eval('() => super.value');
                read() {
                    print(this.field());
                    print(eval('super.value'));
                    try { eval('function inner() { return super.value; }'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { eval('this.#missing'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { eval('(() => function eval() {})'); }
                    catch (error) { print(error instanceof SyntaxError); }
                }
            };
            Object.setPrototypeOf(Derived.prototype, { get value() { return 42; } });
            new Derived().read();
            
// expect: 42
// expect: 42
// expect: true
// expect: true
// expect: true
