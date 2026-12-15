
            var sink = {};
            var outcomes = [];
            for (var binding of ['eval', 'arguments']) {
                var source = 'sink.fn = function ' + binding + '() {};';
                for (var mode = 0; mode < 3; mode++) {
                    try {
                        if (mode === 0) eval("'use strict'; " + source);
                        else if (mode === 1) {
                            (function () { 'use strict'; eval(source); })();
                        } else (0, eval)("'use strict'; " + source);
                        outcomes.push(false);
                    } catch (error) {
                        outcomes.push(error instanceof SyntaxError);
                    }
                    outcomes.push(Object.hasOwn(sink, 'fn'));
                }
            }
            print(outcomes.join(','));
            eval('sink.fn = function eval() {};');
            print(sink.fn.name);
            print(eval("'use strict'; (function () { return this; })()") === undefined);
            (function () {
                'use strict';
                print(eval('(function () { return this; })()') === undefined);
            })();
            print(eval("'use strict'; sink.eval = 1; sink.eval"));
            (function () {
                'use strict';
                print(eval('sink.arguments = 2; sink.arguments'));
            })();
            
// expect: true,false,true,false,true,false,true,false,true,false,true,false
// expect: eval
// expect: true
// expect: true
// expect: 1
// expect: 2
