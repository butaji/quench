
            var original = RegExp;
            RegExp = null;
            var expression = /a/g;
            print(Object.getPrototypeOf(expression) === original.prototype);
            print(original(expression) === expression);
            expression.constructor = undefined;
            print(expression[Symbol.matchAll]('a').next().value[0]);
            print(expression[Symbol.split]('ba')[0]);
            function shadowed(RegExp) { return /b/.test('b'); }
            print(shadowed(null));
            
// expect: true
// expect: true
// expect: a
// expect: b
// expect: true
