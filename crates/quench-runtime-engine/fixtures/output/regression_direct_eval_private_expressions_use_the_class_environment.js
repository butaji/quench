
            var Box = class {
                #value = 42;
                read() {
                    print(eval('this.#value'));
                    print(eval("'use strict'; this.#value"));
                    print(eval('this.#value += 1'));
                    var read = eval('() => this.#value');
                    $262.gc();
                    print(read());
                    print(eval('#value in this'));
                    try { eval('this.#missing'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { (0, eval)('this.#value'); }
                    catch (error) { print(error instanceof SyntaxError); }
                    try { eval('({}).#value'); }
                    catch (error) { print(error instanceof TypeError); }
                }
            };
            new Box().read();
            
// expect: 42
// expect: 42
// expect: 43
// expect: 43
// expect: true
// expect: true
// expect: true
// expect: true
