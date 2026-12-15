
                var initialize, read, nestedRead, calls = 0, seenTarget;
                var instance = {value: 45};
                class Base {
                    constructor() { calls++; seenTarget = new.target; return instance; }
                }
                class Escaping extends Base {
                    constructor() {
                        initialize = () => super();
                        read = () => this;
                        nestedRead = (() => () => this)();
                    }
                }
                try { new Escaping(); } catch (error) { print(error.name); }
                for (var arrow of [read, nestedRead]) {
                    try { arrow(); } catch (error) { print(error.name); }
                }
                $262.gc();
                print(initialize() === instance);
                print(seenTarget === Escaping);
                print(read() === instance); print(nestedRead() === instance);
                try { initialize(); } catch (error) { print(error.name); }
                print(calls); print(read() === instance);
                class Active extends Base {
                    constructor() {
                        var initialize = () => super(), read = () => this;
                        var enclosing = () => {
                            initialize();
                            print(this === read());
                            print(eval('this') === read());
                        };
                        enclosing();
                        print(this === instance);
                    }
                }
                print(new Active() === instance);
                var ordinaryRead;
                class Independent extends Base {
                    constructor() {
                        function ordinary() { return () => this; }
                        ordinaryRead = ordinary();
                        super();
                    }
                }
                new Independent(); print(ordinaryRead() === undefined);
                $262.gc(); print(read() === instance);
// expect: ReferenceError
// expect: ReferenceError
// expect: ReferenceError
// expect: true
// expect: true
// expect: true
// expect: true
// expect: ReferenceError
// expect: 2
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
