
            var symbol=Symbol('entry'),events=[];
            var target=new Proxy({}, {getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return undefined;}});
            var source=new Proxy(target, {get get() {events.push('lookup');$262.gc();return function(object,key,receiver) {
                events.push('trap');return {rank:42,key:key,receiver:receiver};
            };}});
            print(source.entry.rank);print(events.join(','));events=[];
            var receiver={rank:43};var result=Reflect.get(source,symbol,receiver);
            print(result.rank);print(result.key===symbol);print(result.receiver===receiver);print(events.join(','));
            var revocable=Proxy.revocable({get entry() {$262.gc();return this.rank;}}, {get get() {revocable.revoke();$262.gc();return null;}});
            print(Reflect.get(revocable.proxy,'entry',{rank:44}));
            try {revocable.proxy.entry;}catch(error) {print(error instanceof TypeError);}
            revocable=Proxy.revocable({[symbol]:45},{get get() {revocable.revoke();$262.gc();return undefined;}});
            print(revocable.proxy[symbol]);
            try {revocable.proxy[symbol];}catch(error) {print(error instanceof TypeError);}
            
// expect: 42
// expect: lookup,trap,descriptor
// expect: 42
// expect: true
// expect: true
// expect: lookup,trap,descriptor
// expect: 44
// expect: true
// expect: 45
// expect: true
