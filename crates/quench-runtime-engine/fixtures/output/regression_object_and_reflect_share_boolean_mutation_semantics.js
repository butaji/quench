
            var target={},prototype={rank:43},events=[];
            var source=new Proxy(target,{setPrototypeOf(object,proto) {events.push('set');$262.gc();return false;},preventExtensions() {events.push('prevent');$262.gc();return false;}});
            print(Reflect.setPrototypeOf(source,prototype));try {Object.setPrototypeOf(source,prototype);}catch(error) {print(error instanceof TypeError);}
            print(Reflect.preventExtensions(source));try {Object.preventExtensions(source);}catch(error) {print(error instanceof TypeError);}
            print(events.join(','));
            Object.preventExtensions(target);print(Reflect.setPrototypeOf(target,Object.getPrototypeOf(target)));print(Reflect.setPrototypeOf(target,prototype));
            try {Object.setPrototypeOf(target,prototype);}catch(error) {print(error instanceof TypeError);}
            print(Object.setPrototypeOf(Object.prototype,null)===Object.prototype);print(Reflect.setPrototypeOf(Object.prototype,prototype));
            var plain={},other=Object.create(plain);print(Reflect.setPrototypeOf(plain,other));
            var reads=0;var exotic=new Proxy({}, {getPrototypeOf() {reads++;throw new Error('cycle walk');}});
            print(Reflect.setPrototypeOf(plain,exotic));print(Object.getPrototypeOf(plain)===exotic);print(reads);
            
// expect: false
// expect: true
// expect: false
// expect: true
// expect: set,set,prevent,prevent
// expect: true
// expect: false
// expect: true
// expect: true
// expect: false
// expect: false
// expect: true
// expect: true
// expect: 0
