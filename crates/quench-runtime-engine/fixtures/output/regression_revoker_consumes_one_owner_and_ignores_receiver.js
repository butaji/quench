
            var r=Proxy.revocable({},{}),revoke=r.revoke,proxy=r.proxy;
            print(Reflect.ownKeys(r).join(','));print(Reflect.getOwnPropertyDescriptor(r,'\0quench:proxy-revoke-target')===undefined);
            for (var key of ['proxy','revoke']) {var d=Object.getOwnPropertyDescriptor(r,key);print(d.writable&&d.enumerable&&d.configurable);}
            print(revoke.name);print(revoke.length);
            var poison=new Proxy({}, {get() {throw new Error('receiver read');}});
            print(Reflect.apply(revoke,poison,[poison]));print(revoke.call(poison));print(revoke.apply(poison,[]));
            try {Reflect.getPrototypeOf(proxy);}catch(error) {print(error instanceof TypeError);}
            print(revoke.name);print(revoke.length);
            
// expect: proxy,revoke
// expect: true
// expect: true
// expect: true
// expect: 
// expect: 0
// expect: undefined
// expect: undefined
// expect: undefined
// expect: true
// expect: 
// expect: 0
