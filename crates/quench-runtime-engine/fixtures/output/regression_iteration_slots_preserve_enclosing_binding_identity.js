
                function counter(value) {
                    var readers = [];
                    for (let i = 0; i < 2; i++) {
                        readers.push(() => [i, value, arguments[0]]);
                        value++;
                    }
                    return readers;
                }
                var readers = counter(0);
                $262.gc();
                print(readers[0]().join(',')); print(readers[1]().join(','));
                function nested() {
                    var readers = [], increment;
                    for (let outer = 0; outer < 1; outer++) {
                        increment = () => ++outer;
                        for (let inner = 0; inner < 2; inner++) {
                            readers.push(() => [outer, inner]);
                        }
                        increment();
                        print(readers[0]().join(',')); print(readers[1]().join(','));
                    }
                    return readers;
                }
                readers = nested();
                $262.gc();
                print(readers[0]().join(',')); print(readers[1]().join(','));
                function blocks() {
                    var readers = [], i = 0, increment;
                    let enclosing = 0;
                    while (i < 2) {
                        let local = i++;
                        readers.push(() => [local, enclosing]);
                        enclosing++;
                        increment = () => ++local;
                    }
                    print(increment());
                    return readers;
                }
                readers = blocks();
                $262.gc();
                print(readers[0]().join(',')); print(readers[1]().join(','));
            
// expect: 0,2,2
// expect: 1,2,2
// expect: 1,0
// expect: 1,1
// expect: 1,0
// expect: 1,1
// expect: 2
// expect: 0,2
// expect: 2,2
