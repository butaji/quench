
            function factory(value) {
                return function self() {
                    print(self === arguments.callee);
                    $262.gc();
                    return value;
                };
            }
            var first = factory(42);
            var second = factory(43);
            $262.gc();
            print(first());
            print(second());
            $262.gc();
            print(first());
            
// expect: true
// expect: 42
// expect: true
// expect: 43
// expect: true
// expect: 42
