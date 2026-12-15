
            var symbol=Symbol('entry');
            function source() {return new Proxy({first:42, later:43, [symbol]:44}, {
                getOwnPropertyDescriptor(object,key) {$262.gc(); return Reflect.getOwnPropertyDescriptor(object,key);},
                get(object,key) {$262.gc(); return Reflect.get(object,key);}
            });}
            var target=Object.assign(1,source());
            print(target.valueOf()); print(target.first);print(target.later);print(target[symbol]);
            var spread={...source()};print(spread.first);print(spread.later);print(spread[symbol]);
            var {first,...rest}=source(); print(first);print(Object.hasOwn(rest,'first'));print(rest.later);print(rest[symbol]);
            var getterReads=0;
            var overwritten={get first() {getterReads++;return 99;},...{first:42}};
            print(overwritten.first);print(Object.getOwnPropertyDescriptor(overwritten,'first').writable);print(getterReads);
            var setterCalls=0;
            Object.assign({set first(value) {$262.gc();setterCalls++;print(value.rank);}}, {get first() {$262.gc();return {rank:45};}});
            print(setterCalls);
            Object.assign=function() {throw new Error('overridden assign');};
            print(({...{first:46}}).first);print(Object.keys({...null,...undefined}).length);
            
// expect: 1
// expect: 42
// expect: 43
// expect: 44
// expect: 42
// expect: 43
// expect: 44
// expect: 42
// expect: false
// expect: 43
// expect: 44
// expect: 42
// expect: true
// expect: 0
// expect: 45
// expect: 1
// expect: 46
// expect: 0
