
            var target={};Object.defineProperty(target,'entry',{value:1,writable:true,configurable:false});
            var descriptor={value:2,writable:true,configurable:false};
            var source=new Proxy(target,{getOwnPropertyDescriptor() {return descriptor;}});
            print(Object.getOwnPropertyDescriptor(source,'entry').value);
            descriptor.writable=false;try {Object.getOwnPropertyDescriptor(source,'entry');}catch(error) {print(error instanceof TypeError);}
            descriptor={get:undefined,configurable:false};try {Object.getOwnPropertyDescriptor(source,'entry');}catch(error) {print(error instanceof TypeError);}
            var revocable=Proxy.revocable({entry:45},{get getOwnPropertyDescriptor() {revocable.revoke();$262.gc();return undefined;}});
            print(Object.getOwnPropertyDescriptor(revocable.proxy,'entry').value);
            try {Object.getOwnPropertyDescriptor(revocable.proxy,'entry');}catch(error) {print(error instanceof TypeError);}
            var badKey={toString() {throw {kind:'key'};}};
            try {Object.getOwnPropertyDescriptor(null,badKey);}catch(error) {print(error instanceof TypeError);}
            
// expect: 2
// expect: true
// expect: true
// expect: 45
// expect: true
// expect: true
