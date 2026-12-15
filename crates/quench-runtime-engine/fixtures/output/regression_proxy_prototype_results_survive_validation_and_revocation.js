
            var target=new Proxy({}, {isExtensible(object) {$262.gc();return Reflect.isExtensible(object);}});
            var source=new Proxy(target, {getPrototypeOf() {return {rank:42};}});
            print(Object.getPrototypeOf(source).rank);print(Reflect.getPrototypeOf(source).rank);
            var revocable=Proxy.revocable(Object.create({rank:43}), {get getPrototypeOf() {revocable.revoke();$262.gc();return null;}});
            print(Object.getPrototypeOf(revocable.proxy).rank);
            try {Object.getPrototypeOf(revocable.proxy);}catch(error) {print(error instanceof TypeError);}
            print(Object.getPrototypeOf('ab')===String.prototype);
            
// expect: 42
// expect: 42
// expect: 43
// expect: true
// expect: true
