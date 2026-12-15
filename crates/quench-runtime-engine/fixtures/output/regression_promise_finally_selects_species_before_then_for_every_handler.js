
            var foreign = $262.createRealm().global;
            var finallyMethod = foreign.Promise.prototype.finally;
            for (var handler of [undefined, 1, function() {}]) {
                var order = [];
                var source = {
                    get constructor() {order.push('constructor'); $262.gc(); return {
                        get [Symbol.species]() {order.push('species'); $262.gc(); return undefined;}
                    };},
                    get then() {order.push('then'); $262.gc(); return function(a, b) {
                        order.push('call'); print(handler === undefined || handler === 1 ? a === handler && b === handler : typeof a === 'function' && typeof b === 'function');
                        return 42;
                    };}
                };
                print(finallyMethod.call(source, handler)); print(order.join(','));
            }
            var reads = 0, marker = {};
            var invalid = {constructor: {[Symbol.species]: () => {}}, get then() {reads++; throw marker;}};
            try {finallyMethod.call(invalid);} catch (error) {print(error instanceof foreign.TypeError);}
            print(reads);
            var abrupt = {get constructor() {throw marker;}, get then() {reads++;}};
            try {finallyMethod.call(abrupt, null);} catch (error) {print(error === marker);}
            print(reads);
            for (var primitive of [1, true, 's', Symbol(), 1n]) {
                try {finallyMethod.call(primitive);} catch (error) {print(error instanceof foreign.TypeError);}
            }
            
// expect: true
// expect: 42
// expect: constructor,species,then,call
// expect: true
// expect: 42
// expect: constructor,species,then,call
// expect: true
// expect: 42
// expect: constructor,species,then,call
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
