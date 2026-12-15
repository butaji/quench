
            var created = Function('return typeof anonymous');
            print(created.name);
            print(created.length);
            print(created());
            print(created.toString().startsWith('function anonymous('));
            print(Function('return function() {return typeof anonymous;}')()());
            print(Function("return function() {eval(''); return typeof anonymous;}")()());
            print(Function("return eval('(typeof anonymous)')")());
            print(Function("'use strict'; return typeof anonymous")());
            try {Function('return anonymous')(); print(false);}
            catch (error) {print(error instanceof ReferenceError);}
            globalThis.anonymous = 42;
            print(Function('return anonymous')());
            print(Function('return function() {return anonymous;}')()());
            delete globalThis.anonymous;
            print(Function('anonymous', 'return anonymous')(43));
            print(Function('var anonymous = 44; return anonymous')());
            print((function anonymous() {return typeof anonymous;})());
            var Generator = (function*() {}).constructor;
            var Async = (async function() {}).constructor;
            var AsyncGenerator = (async function*() {}).constructor;
            for (var Constructor of [Generator, Async, AsyncGenerator]) {
                print(Constructor('return typeof anonymous').name);
            }
            print(Generator('return typeof anonymous')().next().value);
            Async('return typeof anonymous')().then(print);
            AsyncGenerator('return typeof anonymous')().next().then(function(step) {
                print(step.value);
            });
            
// expect: anonymous
// expect: 0
// expect: undefined
// expect: true
// expect: undefined
// expect: undefined
// expect: undefined
// expect: undefined
// expect: true
// expect: 42
// expect: 42
// expect: 43
// expect: 44
// expect: function
// expect: anonymous
// expect: anonymous
// expect: anonymous
// expect: undefined
// expect: undefined
// expect: undefined
