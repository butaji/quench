
            for (var remove of [false,true]) {
                var events=[],handler={};
                Object.defineProperty(handler,remove?'deleteProperty':'has',{get() {events.push('lookup');$262.gc();return function(object,key) {events.push('trap:'+key);return true;};}});
                var source=new Proxy({},handler),key={toString() {events.push('key');$262.gc();return 'entry';}};
                print(remove?Reflect.deleteProperty(source,key):key in source);print(events.join(','));
                events=[];var revoked=Proxy.revocable({},handler);revoked.revoke();
                key={toString() {events.push('key');throw {kind:'coercion'};}};
                try {if (remove) Reflect.deleteProperty(revoked.proxy,key);else print(key in revoked.proxy);}catch(error) {print(error.kind);}
                print(events.join(','));
                events=[];revoked=Proxy.revocable({},handler);
                key={toString() {events.push('key');revoked.revoke();$262.gc();return 'entry';}};
                try {if (remove) Reflect.deleteProperty(revoked.proxy,key);else print(key in revoked.proxy);}catch(error) {print(error instanceof TypeError);}
                print(events.join(','));
            }
            
// expect: true
// expect: key,lookup,trap:entry
// expect: coercion
// expect: key
// expect: true
// expect: key
// expect: true
// expect: key,lookup,trap:entry
// expect: coercion
// expect: key
// expect: true
// expect: key
