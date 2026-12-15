
            function outcome(action) {try {return String(action());} catch(error) {return error instanceof TypeError ? 'TypeError' : error;}}
            var events=[];
            print(outcome(function() {return Reflect.ownKeys(new Proxy({}, {ownKeys() {return {
                length:2, get 0() {events.push('invalid'); return undefined;},
                get 1() {events.push('later'); throw 'later error';}
            };}}));})); print(events.join(','));
            for (var sealed of [false,true]) {
                var events=[], target={first:42, later:43};
                Object.defineProperty(target,'first',{configurable:false});
                if (sealed) Object.preventExtensions(target);
                var inner=new Proxy(target, {isExtensible(object) {events.push('extensible'); $262.gc(); return Reflect.isExtensible(object);},
                    ownKeys(object) {events.push('target-keys'); $262.gc(); return Reflect.ownKeys(object);},
                    getOwnPropertyDescriptor(object,key) {events.push('descriptor:' + key); $262.gc(); return Reflect.getOwnPropertyDescriptor(object,key);}});
                var outer=new Proxy(inner,{ownKeys() {events.push('trap'); return ['later','first'];}});
                print(Reflect.ownKeys(outer).join(',')); print(events.join(','));
                events=[];
                print(outcome(function() {return Reflect.ownKeys(new Proxy(inner,{ownKeys() {events.push('trap'); return ['later'];}}));}));
                print(events.join(','));
            }
            
// expect: TypeError
// expect: invalid
// expect: later,first
// expect: trap,extensible,target-keys,descriptor:first,descriptor:later
// expect: TypeError
// expect: trap,extensible,target-keys,descriptor:first,descriptor:later
// expect: later,first
// expect: trap,extensible,target-keys,descriptor:first,descriptor:later
// expect: TypeError
// expect: trap,extensible,target-keys,descriptor:first,descriptor:later
