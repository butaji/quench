
            var functions = [];
            for (var index = 0; index < 2; index++) {
              functions.push(function self() { return [self, arguments.callee]; });
            }
            for (var f of functions) { var result = f(); print(result[0] === f); print(result[1] === f); }
            $262.gc();
            for (var f of functions) { var result = f(); print(result[0] === f); print(result[1] === f); }
            var generators = [];
            for (var index = 0; index < 2; index++) { generators.push(function* self() { yield self; yield arguments.callee; }); }
            for (var f of generators) { var iterator = f(); $262.gc(); print(iterator.next().value === f); $262.gc(); print(iterator.next().value === f); }
            var asynchronous = [];
            for (var index = 0; index < 2; index++) { asynchronous.push(async function self() { print(self === asynchronous[index]); }); }
            for (var index = 0; index < 2; index++) { asynchronous[index](); }
            var firstPrototype = {label: 17}, secondPrototype = {label: 19};
            generators[0].prototype = firstPrototype; generators[1].prototype = secondPrototype;
            print(Object.getPrototypeOf(generators[0]()) === firstPrototype);
            print(Object.getPrototypeOf(generators[1]()) === secondPrototype);
            var simple = [], recursive = [];
            for (var index = 0; index < 2; index++) {
              simple.push(function self() { return self; });
              recursive.push(function self(n) { if (n) return self(n - 1); return [self, arguments.callee]; });
            }
            for (var f of simple) print(f() === f);
            for (var f of recursive) { var result = f(3); print(result[0] === f); print(result[1] === f); }
            var awaited = [], asyncGenerators = [];
            for (var index = 0; index < 2; index++) {
              awaited.push(async function self(expected) { await 0; $262.gc(); print(self === expected); print(arguments.callee === expected); });
              asyncGenerators.push(async function* self() { yield self; yield arguments.callee; });
            }
            for (var f of awaited) f(f);
            (async function() {
              for (var f of asyncGenerators) {
                var iterator = f(); $262.gc(); print((await iterator.next()).value === f);
                $262.gc(); print((await iterator.next()).value === f);
              }
            })();
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
