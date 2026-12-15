
            function verify(name) {
                var events = [];
                var source = {get first() {events.push('get:first'); return 42;},
                    get later() {events.push('get:later'); return 43;}};
                class Constructor extends Promise {static resolve(value) {
                    events.push('resolve'); delete source.later; $262.gc();
                    return {then(resolve) {events.push('then'); resolve(value);}};
                }}
                Promise[name].call(Constructor, source).then(function(result) {
                    print(events.join(',')); print(Object.keys(result).join(','));
                    print(name === 'allKeyed' ? result.first : result.first.value);
                });
            }
            Object.defineProperty(Array.prototype, Symbol.iterator, {get() {throw 'synthetic iterator';}, configurable:true});
            verify('allKeyed'); verify('allSettledKeyed');
            
// expect: get:first,resolve,then
// expect: first
// expect: 42
// expect: get:first,resolve,then
// expect: first
// expect: 42
