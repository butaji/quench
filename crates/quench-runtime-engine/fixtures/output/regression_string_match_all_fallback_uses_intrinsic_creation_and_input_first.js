
            var original=RegExp,globalDescriptor=Object.getOwnPropertyDescriptor(globalThis,'RegExp'),globalReads=0,descriptor=Object.getOwnPropertyDescriptor(original.prototype,Symbol.matchAll);
            Object.defineProperty(globalThis,'RegExp',{configurable:true,get(){globalReads++;throw 'global';}});
            for(var kind of ['object','primitive']){
                var log=[];
                Object.defineProperty(original.prototype,Symbol.matchAll,{configurable:true,get(){$262.gc();log.push('invoke:get');return function(input){$262.gc();log.push('invoke:'+input.charCodeAt(0));return Object.getPrototypeOf(this)===original.prototype&&this.source==='a'&&this.flags==='g';};}});
                var input={[Symbol.toPrimitive](hint){$262.gc();log.push('input:'+hint);return String.fromCharCode(55296,97);}};
                var pattern=kind==='primitive'?'a':{get [Symbol.match](){log.push('is-regexp');return false;},get [Symbol.matchAll](){log.push('method');return null;},[Symbol.toPrimitive](hint){$262.gc();log.push('pattern:'+hint);return 'a';}};
                print(String.prototype.matchAll.call(input,pattern));print(log.join(','));
            }
            print(globalReads);Object.defineProperty(globalThis,'RegExp',globalDescriptor);Object.defineProperty(original.prototype,Symbol.matchAll,descriptor);
            var pattern=/a/g;pattern[Symbol.matchAll]=null;var iterator=String.prototype.matchAll.call('/a/g',pattern);print(iterator.next().value[0]);
            var hooks=0;Object.defineProperty(String.prototype,Symbol.matchAll,{configurable:true,get(){hooks++;throw 'hook';}});
            var iterator=String.prototype.matchAll.call('a','a');print(iterator.next().value[0]);print(hooks);delete String.prototype[Symbol.matchAll];
        
// expect: true
// expect: is-regexp,method,input:string,pattern:string,invoke:get,invoke:55296
// expect: true
// expect: input:string,invoke:get,invoke:55296
// expect: 0
// expect: /a/g
// expect: a
// expect: 0
