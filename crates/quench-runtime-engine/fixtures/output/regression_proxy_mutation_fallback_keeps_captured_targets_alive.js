
            var revocable=Proxy.revocable({}, {get setPrototypeOf() {revocable.revoke();$262.gc();return null;}});
            print(Reflect.setPrototypeOf(revocable.proxy,{rank:42}));
            revocable=Proxy.revocable({}, {get preventExtensions() {revocable.revoke();$262.gc();return undefined;}});
            print(Reflect.preventExtensions(revocable.proxy));
            try {Object.preventExtensions(revocable.proxy);}catch(error) {print(error instanceof TypeError);}
            revocable=Proxy.revocable({},{});revocable.revoke();
            var object={};print(Object.setPrototypeOf(object,revocable.proxy)===object);print(Object.getPrototypeOf(object)===revocable.proxy);
            print(Object.setPrototypeOf(1,null));print(Object.preventExtensions(null));
            
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 1
// expect: null
