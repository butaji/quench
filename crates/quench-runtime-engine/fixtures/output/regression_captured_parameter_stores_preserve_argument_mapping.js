
            function escaped(x) {
              var args = arguments;
              return {args: args, set() { eval(''); x = 7; return x; }};
            }
            var retained = escaped(4); $262.gc(); print(retained.set()); print(retained.args[0]);
            function disconnected(x) {
              delete arguments[0];
              function inner() { eval(''); x = 7; }
              inner(); print(x); print(arguments[0]);
            }
            disconnected(4);
            function unmapped(x) {
              'use strict';
              function inner() { eval(''); x = 7; }
              inner(); print(x); print(arguments[0]);
            }
            unmapped(4);
            
// expect: 7
// expect: 7
// expect: 7
// expect: undefined
// expect: 7
// expect: 4
