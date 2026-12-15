
            function countArguments(a, b, c, d) {
                return (() => arguments.length)();
            }
            function evalArgumentsLength() {
                eval("arguments.length = 42");
                return arguments.length;
            }
            print(countArguments());
            print(countArguments(1, 2, 3));
            print(countArguments(1, 2, 3, 4));
            print(evalArgumentsLength());
            
// expect: 0
// expect: 3
// expect: 4
// expect: 42
