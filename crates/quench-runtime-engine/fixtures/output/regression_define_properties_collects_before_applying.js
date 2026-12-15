
            var target = {}, calls = 0;
            var proxy = new Proxy(target, {defineProperty() {calls++; return true;}});
            try {Object.defineProperties(proxy, {first:{value:1}, second:{get:1}});}
            catch (error) {print(error instanceof TypeError);}
            print(calls); print(Object.keys(target).length);
            var events = [];
            var input = {
                get first() {events.push('get-first'); return {get value() {events.push('value-first'); $262.gc(); return {rank:42};}, configurable:true};},
                get second() {events.push('get-second'); $262.gc(); return {get value() {events.push('value-second'); return 43;}, configurable:true};}
            };
            target = {};
            proxy = new Proxy(target, {defineProperty(object,key,descriptor) {
                events.push('define-' + key); $262.gc(); return Reflect.defineProperty(object,key,descriptor);
            }});
            print(Object.defineProperties(proxy,input) === proxy);
            print(events.join(',')); print(target.first.rank); print(target.second);
            
// expect: true
// expect: 0
// expect: 0
// expect: true
// expect: get-first,value-first,get-second,value-second,define-first,define-second
// expect: 42
// expect: 43
