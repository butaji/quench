
            var foreign = $262.createRealm().global;
            var error = new foreign.Error('foreign');
            print(Error.isError(error)); print(foreign.Error.isError(new Error('local')));
            print(Error.isError(new Proxy(error, {})));
            var stack = Object.getOwnPropertyDescriptor(new Error(), 'stack').get;
            print(stack.call({'\0quench:error-brand':true}) === undefined);
            error['\0quench:error-brand'] = false;
            $262.gc(); print(stack.call(error).split('\n')[0]);
            Promise.any([]).catch(function(error) {
                print(Error.isError(error)); print(Object.hasOwn(error, '\0quench:error-brand'));
                error['\0quench:error-brand'] = false;
                $262.gc(); print(Error.isError(error)); print(Object.prototype.toString.call(error));
            });
            for (var value of [Object('s'), Object(1), Object(true), Object(1n), Object(Symbol()), [], function() {}])
                print(Error.isError(value));
            
// expect: true
// expect: true
// expect: false
// expect: true
// expect: Error: foreign
// expect: false
// expect: false
// expect: false
// expect: false
// expect: false
// expect: false
// expect: false
// expect: true
// expect: false
// expect: true
// expect: [object Error]
