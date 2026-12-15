
            var functions = [Array, Object.prototype.toString, decodeURI, Math.asin,
                String.prototype.blink, RegExp.prototype[Symbol.split],
                Object.getOwnPropertyDescriptor(RegExp.prototype, 'flags').get,
                Object.getOwnPropertyDescriptor(Object.prototype, '__proto__').get,
                Object.getOwnPropertyDescriptor(Object.prototype, '__proto__').set];
            var stringify = Function.prototype.toString;
            for (var fn of functions) print(stringify.call(fn));
            var original = stringify.call(Array);
            var bound = Array.bind();
            Object.defineProperty(Array, 'name', {get() {
                $262.gc(); throw new Error('name must not be read');
            }});
            $262.gc();
            print(stringify.call(Array) === original);
            print(stringify.call(new Proxy(Array, {get() {
                throw new Error('proxy trap must not run');
            }})));
            print(stringify.call(bound));
            print(stringify.call(function actual() { return 42; }));
            print(stringify.call(async function /* async */ () { return 42; }));
            print(stringify.call(function* /* generator */ () { yield 42; }));
            Object.freeze(Array);
            print(Object.isFrozen(Array));
            print(Object.isFrozen(new Proxy(Array, {})));
            var thrower = (function() {
                'use strict';
                return Object.getOwnPropertyDescriptor(arguments, 'callee').get;
            })();
            print(Object.isFrozen(thrower));
            print(Reflect.ownKeys(thrower).sort().join(','));
            
// expect: function Array() { [native code] }
// expect: function toString() { [native code] }
// expect: function decodeURI() { [native code] }
// expect: function asin() { [native code] }
// expect: function blink() { [native code] }
// expect: function [Symbol.split]() { [native code] }
// expect: function get flags() { [native code] }
// expect: function get __proto__() { [native code] }
// expect: function set __proto__() { [native code] }
// expect: true
// expect: function () { [native code] }
// expect: function () { [native code] }
// expect: function actual() { return 42; }
// expect: async function /* async */ () { return 42; }
// expect: function* /* generator */ () { yield 42; }
// expect: true
// expect: true
// expect: true
// expect: length,name
