
            for (var source of [
                'eval = 1;', 'eval++;', '++arguments;',
                '\\u0065val = 1;', '({ value: eval } = { value: 1 });'
            ]) {
                try {
                    eval("'use strict'; " + source);
                    print(false);
                } catch (error) {
                    print(error instanceof SyntaxError);
                }
            }
            print(eval("'use strict'; ({ eval: 1, arguments: 2 }).eval"));
            print(eval("'use strict'; /eval=/.source"));
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 1
// expect: eval=
