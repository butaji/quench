
            var marker = '\0quench:error-brand';
            var forged = {[marker]: true};
            print(Error.isError(forged));
            print(Object.prototype.toString.call(forged));
            var error = new Error('real');
            print(Object.hasOwn(error, marker));
            error[marker] = false;
            print(Error.isError(error));
            print(Object.prototype.toString.call(error));
            delete error[marker];
            print(Error.isError(error));
            print(Error.isError(Object.create(error)));
            print(Error.isError(Error.prototype));
            var traps = 0;
            var proxy = new Proxy(error, {get() {traps++; throw 'get';}, getOwnPropertyDescriptor() {traps++; throw 'descriptor';}});
            print(Error.isError(proxy));
            var revoked = Proxy.revocable(error, {}); revoked.revoke();
            print(Error.isError(revoked.proxy)); print(traps);
            class Custom extends Error {}
            var custom = new Custom('subclass');
            Object.setPrototypeOf(custom, null);
            $262.gc(); print(Error.isError(custom)); print(Error.isError(error));
            error[Symbol.toStringTag] = 'Custom';
            print(Object.prototype.toString.call(error));
            for (var constructor of [Error, EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError])
                print(Error.isError(new constructor('native')));
            print(Error.isError(new AggregateError([], 'aggregate')));
            print(Error.isError(new SuppressedError(1, 2, 'suppressed')));
            try {null.value;} catch (caught) {print(Error.isError(caught));}
            
// expect: false
// expect: [object Object]
// expect: false
// expect: true
// expect: [object Error]
// expect: true
// expect: false
// expect: false
// expect: false
// expect: false
// expect: 0
// expect: true
// expect: true
// expect: [object Custom]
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
