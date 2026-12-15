
            var globalValue = 17;
            function existing(value) {
                var read = eval('var value = 4; (function() {return value;})');
                print(read()); print(value);
                value = 7;
                print(read()); print(value);
                eval('value = 9');
                print(read()); print(value);
                print(eval('delete value'));
                return read;
            }
            var escaped = existing(2);
            print(escaped()); print(globalValue);
            function initialized() {
                var value;
                eval('var value');
                value = 11;
                print(eval('value'));
            }
            initialized();
            function nested() {
                var value = 'outer';
                print(eval('var value = "inner"; eval("value")'));
                print(value);
            }
            nested();
            var arrow = (p = eval('var arguments = "param"'), q = () => arguments) => {
                var arguments = 'local';
                print(q()); print(arguments);
            };
            arrow();
            
// expect: 4
// expect: 4
// expect: 7
// expect: 7
// expect: 9
// expect: 9
// expect: false
// expect: 9
// expect: 17
// expect: 11
// expect: inner
// expect: inner
// expect: param
// expect: local
