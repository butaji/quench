
            var original=RegExp,globalDescriptor=Object.getOwnPropertyDescriptor(globalThis,'RegExp'),globalReads=0;
            Object.defineProperty(globalThis,'RegExp',{configurable:true,get(){globalReads++;throw 'global';}});
            for(var name of ['match','search']) {
                var sym=Symbol[name],descriptor=Object.getOwnPropertyDescriptor(original.prototype,sym),log=[];
                Object.defineProperty(original.prototype,sym,{configurable:true,get(){$262.gc();log.push('invoke:get');return function(text){$262.gc();log.push('invoke:'+text.charCodeAt(0));return Object.getPrototypeOf(this)===original.prototype&&this.source==='a';};}});
                var input={[Symbol.toPrimitive](hint){$262.gc();log.push('input:'+hint);return String.fromCharCode(55296,97);}};
                var pattern={get [sym](){log.push('method');return null;},[Symbol.toPrimitive](hint){$262.gc();log.push('pattern:'+hint);return 'a';}};
                if(name==='search')Object.defineProperty(pattern,Symbol.match,{get(){throw 'IsRegExp';}});
                print(String.prototype[name].call(input,pattern));print(log.join(','));
                Object.defineProperty(original.prototype,sym,descriptor);
            }
            print(globalReads);Object.defineProperty(globalThis,'RegExp',globalDescriptor);
            var pattern=/a/;pattern[Symbol.match]=null;print(String.prototype.match.call('/a/',pattern)[0]);
            var pattern=/a/;pattern[Symbol.search]=null;print(String.prototype.search.call('/a/',pattern));
        
// expect: true
// expect: method,input:string,pattern:string,invoke:get,invoke:55296
// expect: true
// expect: method,input:string,pattern:string,invoke:get,invoke:55296
// expect: 0
// expect: /a/
// expect: 0
