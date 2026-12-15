
                var other = $262.createRealm().global;
                print(other.JSON !== JSON);
                for (var name of ['parse', 'stringify', 'rawJSON', 'isRawJSON']) {
                    print(other.JSON[name] !== JSON[name]);
                    print(Object.getPrototypeOf(other.JSON[name]) === other.Function.prototype);
                    var descriptor = Object.getOwnPropertyDescriptor(other.JSON, name);
                    print(descriptor.writable && !descriptor.enumerable && descriptor.configurable);
                }
                print(Object.getPrototypeOf(other.JSON) === other.Object.prototype);
                print(Object.getPrototypeOf(other.JSON.parse('{}')) === other.Object.prototype);
                other.JSON.parse('1', function (key, value, context) {
                    print(Object.getPrototypeOf(context) === other.Object.prototype);
                    print(Object.getPrototypeOf(this) === other.Object.prototype);
                    return value;
                });
                try { other.JSON.rawJSON(Symbol('x')); }
                catch (error) { print(error instanceof other.TypeError); print(error instanceof TypeError); }
                try { other.JSON.rawJSON(undefined); }
                catch (error) { print(error instanceof other.SyntaxError); print(error instanceof SyntaxError); }
                try { other.JSON.parse('invalid'); }
                catch (error) { print(error instanceof other.SyntaxError); }
                try { other.JSON.stringify(1n); }
                catch (error) { print(error instanceof other.TypeError); }
                try { other.JSON.rawJSON({toString() { throw new SyntaxError('guest'); }}); }
                catch (error) { print(error instanceof SyntaxError); print(error instanceof other.SyntaxError); }
                JSON.parse = 0; other.JSON.rawJSON = 0;
                var fresh = $262.createRealm().global;
                print(typeof fresh.JSON.parse); print(typeof fresh.JSON.rawJSON);
                print(fresh.JSON !== JSON && fresh.JSON !== other.JSON);
                $262.gc(); print(fresh.JSON.stringify([1]));
            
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
// expect: false
// expect: true
// expect: false
// expect: true
// expect: true
// expect: true
// expect: false
// expect: function
// expect: function
// expect: true
// expect: [1]
