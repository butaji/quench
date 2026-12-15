
            for (var remove of [false,true]) {
                var events=[],raw={};Object.defineProperty(raw,'entry',{value:42,configurable:false});
                var target=new Proxy(raw,{getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},isExtensible() {events.push('extensible');throw {kind:'extensible'};}});
                var source=new Proxy(target,{has() {events.push('has');return false;},deleteProperty() {events.push('delete');return true;}});
                try {if (remove) Reflect.deleteProperty(source,'entry');else Reflect.has(source,'entry');}catch(error) {print(error instanceof TypeError);}
                print(events.join(','));
                events=[];raw={entry:42};target=new Proxy(raw,{getOwnPropertyDescriptor(object,key) {events.push('descriptor');$262.gc();return Reflect.getOwnPropertyDescriptor(object,key);},isExtensible(object) {events.push('extensible');$262.gc();return Reflect.isExtensible(object);}});
                source=new Proxy(target,{has() {events.push('has');return false;},deleteProperty() {events.push('delete');return true;}});
                print(remove?Reflect.deleteProperty(source,'entry'):Reflect.has(source,'entry'));print(events.join(','));
                Object.preventExtensions(raw);events=[];
                try {if (remove) Reflect.deleteProperty(source,'entry');else Reflect.has(source,'entry');}catch(error) {print(error instanceof TypeError);}
                print(events.join(','));
            }
            
// expect: true
// expect: has,descriptor
// expect: false
// expect: has,descriptor,extensible
// expect: true
// expect: has,descriptor,extensible
// expect: true
// expect: delete,descriptor
// expect: true
// expect: delete,descriptor,extensible
// expect: true
// expect: delete,descriptor,extensible
