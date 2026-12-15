
            var value = 42;
            function owner() {
                eval('var value = 5');
                var access = eval('(function(action) { if (action === "set") value = 9; return value; })');
                print(access()); print(value);
                value = 8;
                print(access()); print(value);
                access('set');
                print(access()); print(value);
                eval('var another = 1');
                print(access()); print(value);
                function shadow() {var value = 41; return eval('value');}
                print(shadow());
                print(access('delete'));
                return [access, () => value, () => eval('delete value')];
            }
            var escaped = owner();
            $262.gc();
            print(escaped[0]('set')); print(escaped[1]());
            print(escaped[2]()); print(escaped[1]());
            print(value);
            function* generator() {
                eval('var retained = 11');
                var read = () => retained;
                yield read;
                retained = 12;
                yield read;
            }
            var iterator = generator();
            var read = iterator.next().value;
            print(read()); iterator.next(); print(read());
            
// expect: 5
// expect: 5
// expect: 8
// expect: 8
// expect: 9
// expect: 9
// expect: 9
// expect: 9
// expect: 41
// expect: 9
// expect: 9
// expect: 9
// expect: true
// expect: 42
// expect: 42
// expect: 11
// expect: 12
