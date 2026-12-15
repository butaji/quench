
                var readers = [], initialize, instance = {}, calls = 0;
                class Base {
                    constructor() { calls++; $262.gc(); return instance; }
                }
                class Derived extends Base {
                    constructor() {
                        for (let i = 0; i < 2; i++) {
                            readers.push(() => [i, this, new.target]);
                        }
                        initialize = () => super();
                    }
                }
                try { new Derived(); } catch (error) { print(error.name); }
                for (var read of readers) {
                    try { read(); } catch (error) { print(error.name); }
                }
                print(initialize() === instance);
                $262.gc();
                for (var read of readers) {
                    var result = read();
                    print(result[0]); print(result[1] === instance); print(result[2] === Derived);
                }
                try { initialize(); } catch (error) { print(error.name); }
                print(calls);
                var erase;
                function factory() {
                    var readers = [];
                    eval('var dynamic = 0');
                    for (let i = 0; i < 2; i++) {
                        readers.push(() => [i, dynamic]);
                        eval('dynamic += 1');
                    }
                    erase = () => eval('delete dynamic');
                    return readers;
                }
                var dynamicReaders = factory();
                $262.gc();
                print(dynamicReaders[0]().join(',')); print(dynamicReaders[1]().join(','));
                print(erase());
                for (var read of dynamicReaders) {
                    try { read(); } catch (error) { print(error.name); }
                }
                
// repeat: 3 ReferenceError
// expect: true
// expect: 0
// expect: true
// expect: true
// expect: 1
// expect: true
// expect: true
// expect: ReferenceError
// expect: 2
// expect: 0,2
// expect: 1,2
// expect: true
// expect: ReferenceError
// expect: ReferenceError
