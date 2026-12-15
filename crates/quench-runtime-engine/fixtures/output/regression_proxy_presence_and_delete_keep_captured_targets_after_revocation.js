
            for (var remove of [false,true]) {
                for (var fallback of [false,true]) {
                    var symbol=Symbol('entry'),raw={[symbol]:42},events=[];
                    var target=new Proxy(raw,{getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},isExtensible(object) {events.push('extensible');$262.gc();return Reflect.isExtensible(object);}});
                    var handler={};Object.defineProperty(handler,remove?'deleteProperty':'has',{get() {events.push('lookup');revocable.revoke();$262.gc();
                        if (fallback) return null;
                        return function(object,key) {events.push('trap');$262.gc();print(this===handler);print(object===target);print(key===symbol);return remove;};
                    }});
                    var revocable=Proxy.revocable(target,handler);
                    print(remove?Reflect.deleteProperty(revocable.proxy,symbol):Reflect.has(revocable.proxy,symbol));print(events.join(','));
                    try {if (remove) Reflect.deleteProperty(revocable.proxy,symbol);else Reflect.has(revocable.proxy,symbol);}catch(error) {print(error instanceof TypeError);}
                }
                events=[];target=new Proxy({}, {getOwnPropertyDescriptor() {events.push('descriptor');$262.gc();return undefined;},isExtensible() {events.push('extensible');throw new Error('unexpected');}});
                var source=new Proxy(target,{has() {return false;},deleteProperty() {return true;}});
                print(remove?Reflect.deleteProperty(source,'missing'):Reflect.has(source,'missing'));print(events.join(','));
            }
            
// repeat: 3 true
// expect: false
// expect: lookup,trap,descriptor,extensible
// expect: true
// expect: true
// expect: lookup
// expect: true
// expect: false
// expect: descriptor
// repeat: 4 true
// expect: lookup,trap,descriptor,extensible
// expect: true
// expect: true
// expect: lookup
// expect: true
// expect: true
// expect: descriptor
