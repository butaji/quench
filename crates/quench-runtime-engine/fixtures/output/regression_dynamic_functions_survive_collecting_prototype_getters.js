
            var constructors = [Function, (async function() {}).constructor, (function*() {}).constructor, (async function*() {}).constructor];
            for (var Constructor of constructors) {
                var prototype = {rank: 42};
                var reads = 0;
                var target = new Proxy(function Target() {}, {get(object, key, receiver) {
                    if (key === 'prototype') {reads++; $262.gc(); return prototype;}
                    return Reflect.get(object, key, receiver);
                }});
                var result = Reflect.construct(Constructor, ['return 42'], target);
                print(typeof result);
                print(Object.getPrototypeOf(result) === prototype);
                print(Function.prototype.toString.call(result).includes('return 42'));
                print(reads);
            }
            
// expect: function
// expect: true
// expect: true
// expect: 1
// expect: function
// expect: true
// expect: true
// expect: 1
// expect: function
// expect: true
// expect: true
// expect: 1
// expect: function
// expect: true
// expect: true
// expect: 1
