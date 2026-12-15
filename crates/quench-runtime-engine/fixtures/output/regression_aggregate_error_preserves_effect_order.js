
            var log = [];
            var prototype = {};
            var target = new Proxy(function Other() {}, {get(object, key, receiver) {
                if (key === 'prototype') {log.push('prototype'); $262.gc(); return prototype;}
                return Reflect.get(object, key, receiver);
            }});
            var cause = {marker: 7};
            var options = new Proxy({}, {
                has(object, key) {log.push('has'); $262.gc(); return true;},
                get(object, key) {log.push('cause'); $262.gc(); return cause;}
            });
            var source = {get [Symbol.iterator]() {log.push('iterator'); $262.gc(); return function() {
                var index = 0;
                return {next() {log.push('next'); $262.gc(); return index++ ? {done: true} : {value: {rank: 1}, done: false};}};
            };}};
            var message = {toString() {log.push('message'); $262.gc(); return 'message';}};
            var error = Reflect.construct(AggregateError, [source, message, options], target);
            print(log.join(','));
            print(Object.getPrototypeOf(error) === prototype);
            print(error.cause === cause);
            print(error.errors[0].rank);
            for (var key of ['message', 'cause', 'errors']) {
                var descriptor = Object.getOwnPropertyDescriptor(error, key);
                print(descriptor.writable && descriptor.configurable && !descriptor.enumerable);
            }
            var SavedAggregateError = AggregateError;
            AggregateError = function Poison() {};
            function InvalidPrototypeTarget() {}
            InvalidPrototypeTarget.prototype = null;
            var fallback = Reflect.construct(SavedAggregateError, [[]], InvalidPrototypeTarget);
            print(Object.getPrototypeOf(fallback) === SavedAggregateError.prototype);
            AggregateError = SavedAggregateError;
            for (var mode of ['spread', 'aggregate']) {
                for (var phase of ['next', 'done', 'value']) {
                    var marker = {};
                    var closed = 0;
                    var source = {[Symbol.iterator]() {return {
                        next() {
                            if (phase === 'next') throw marker;
                            return {get done() {if (phase === 'done') throw marker; return false;}, get value() {throw marker;}};
                        },
                        return() {closed++; return {};}
                    };}};
                    try {if (mode === 'spread') [...source]; else new AggregateError(source);}
                    catch (error) {print(error === marker);}
                    print(closed);
                }
            }
            
// expect: prototype,message,has,cause,iterator,next,next
// expect: true
// expect: true
// expect: 1
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
