
            function replace(h = () => arguments) {
                var arguments = 0;
                print(h().length); print(arguments); print(arguments === h());
            }
            replace();
            function copy(h = () => arguments) {
                var arguments;
                print(h() === arguments);
                arguments = 42;
                print(h() === arguments); print(h().length);
            }
            copy();
            function parameter(arguments = 41, h = () => arguments) {
                print(arguments); print(h());
            }
            parameter();
            function write(a = (arguments = 43), h = () => arguments) {
                var arguments;
                print(a); print(arguments); arguments = 44; print(h());
            }
            write();
            function lexical(h = () => arguments) {
                try { print(arguments); } catch (error) {print(error instanceof ReferenceError);}
                let arguments = 44;
                print(arguments); print(h().length);
            }
            lexical();
            function nested(h = () => () => arguments) {
                var arguments = 0;
                print(h()().length);
            }
            nested();
            function mutate(h = () => {arguments = 45; return arguments;}) {
                var arguments;
                print(arguments.length); print(h()); print(arguments.length);
            }
            mutate();
            
// expect: 0
// expect: 0
// expect: false
// expect: true
// expect: false
// expect: 0
// expect: 41
// expect: 41
// expect: 43
// expect: 43
// expect: 43
// expect: true
// expect: 44
// expect: 0
// expect: 0
// expect: 0
// expect: 45
// expect: 0
