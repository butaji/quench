
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var target = {};
                var events = [];
                var descriptor = {enumerable:true, configurable:true,
                    get value() {events.push('value'); $262.gc(); return {rank:42};},
                    get writable() {events.push('writable'); $262.gc(); return true;}};
                define(target, 'answer', descriptor);
                print(target.answer.rank);
                print(events.join(','));
                var descriptor = {enumerable:true, configurable:true,
                    get get() {events.push('get'); $262.gc(); return function() {return 43;};},
                    get set() {events.push('set'); $262.gc(); return function(value) {this.saved = value;};}};
                define(target, 'accessor', descriptor);
                print(target.accessor);
                target.accessor = 44;
                print(target.saved);
                print(events.join(','));
            }
            
// expect: 42
// expect: value,writable
// expect: 43
// expect: 44
// expect: value,writable,get,set
// expect: 42
// expect: value,writable
// expect: 43
// expect: 44
// expect: value,writable,get,set
