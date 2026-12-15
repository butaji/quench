
            for (var trapped of [false,true]) {
                var symbol=Symbol('entry'),events=[];
                var target=new Proxy({first:42,[symbol]:43},{ownKeys(object) {events.push('target');$262.gc();return Reflect.ownKeys(object);}});
                var r=Proxy.revocable(target,{get ownKeys() {events.push('lookup');r.revoke();$262.gc();
                    if (!trapped) return null;
                    return function(object) {events.push('trap');$262.gc();return Reflect.ownKeys(object);};
                }});
                var keys=Reflect.ownKeys(r.proxy);print(keys[0]);print(keys[1]===symbol);print(events.join(','));
                try {Reflect.ownKeys(r.proxy);}catch(error) {print(error instanceof TypeError);}
            }
            var r=Proxy.revocable(function(){},{get construct() {r.revoke();$262.gc();return function(target,args,newTarget) {print(newTarget===r.proxy);return {rank:46};};}});
            print(Reflect.construct(r.proxy,[]).rank);
            
// expect: first
// expect: true
// expect: lookup,target
// expect: true
// expect: first
// expect: true
// expect: lookup,trap,target,target
// expect: true
// expect: true
// expect: 46
