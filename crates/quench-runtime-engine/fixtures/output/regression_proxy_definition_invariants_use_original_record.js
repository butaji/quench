
            for (var define of [Object.defineProperty, Reflect.defineProperty]) {
                var proxy = new Proxy({}, {defineProperty(target,key,descriptor) {
                    descriptor.configurable = true; $262.gc(); return true;
                }});
                try {define(proxy, 'answer', {value:42, configurable:false}); print(false);}
                catch (error) {print(error instanceof TypeError);}
            }
            
// expect: true
// expect: true
