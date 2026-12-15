
            function strict(p) {
                'use strict';
                function inner() {eval('p = 17');}
                inner(); print(p); print(arguments[0]);
            }
            strict(); strict(1);
            function onlyEval(a) {eval('arguments[0] = 28'); return a;}
            print(onlyEval(1));
            function strictOnly(a) {'use strict'; return eval('arguments[0]');}
            print(strictOnly(29));
            function nestedArguments(a) {
                'use strict';
                function inner() {eval('arguments[0] = 30'); return eval('arguments.length');}
                print(inner()); print(arguments[0]);
            }
            nestedArguments(31);
            function escaped(p) {
                return function() {eval('p = 18'); return p;};
            }
            print(escaped(1)());
            function shadow(p) {
                return function() {var p = 2; eval('p = 19'); return p;};
            }
            print(shadow(1)());
            function declare(p) {
                function inner() {eval('var p = 20'); return p;}
                print(inner()); print(p);
            }
            declare(1);
            function lexical() {
                const fixed = 21;
                let mutable = 1;
                function inner() {
                    let local = 1;
                    eval('mutable = 22');
                    try {eval('fixed = 0');} catch (error) {print(error instanceof TypeError);}
                    try {eval('var local');} catch (error) {print(error instanceof SyntaxError);}
                    eval('var fixed = 26'); print(eval('fixed'));
                }
                inner(); print(mutable); print(fixed);
                function tdz() {eval('pending = 0');}
                try {tdz();} catch (error) {print(error instanceof ReferenceError);}
                let pending;
            }
            lexical();
            var named = function self() {
                function inner() {eval('self = 0'); return eval('self');}
                return inner();
            };
            print(named() === named);
            var strictNamed = function self() {
                'use strict';
                function inner() {eval('self = 0');}
                try {inner();} catch (error) {print(error instanceof TypeError);}
            };
            strictNamed();
            var globalValue = 23;
            function globalWrite() {eval('globalValue = 24'); print(eval('globalValue'));}
            globalWrite(); print(globalValue);
            var gets = 0, stored = 23;
            Object.defineProperty(globalThis, 'guestValue', {
                configurable: true, get() {gets++; return stored;}, set(value) {stored = value;}
            });
            function propertyWrite() {eval('guestValue = 25'); print(eval('guestValue'));}
            propertyWrite(); print(gets); print(stored);
            
// expect: 17
// expect: undefined
// expect: 17
// expect: 1
// expect: 28
// expect: 29
// expect: 0
// expect: 31
// expect: 18
// expect: 19
// expect: 20
// expect: 1
// expect: true
// expect: true
// expect: 26
// expect: 22
// expect: 21
// expect: true
// expect: true
// expect: true
// expect: 24
// expect: 24
// expect: 25
// expect: 1
// expect: 25
