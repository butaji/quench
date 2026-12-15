
            for(var name of ['replace','replaceAll']){
                var log=[],input={[Symbol.toPrimitive](){throw 'input';}},replacement={[Symbol.toPrimitive](){throw 'replacement';}},record={};
                var search={get [Symbol.match](){log.push('is-regexp');return true;},get flags(){log.push('flags');return 'g';},get [Symbol.replace](){log.push('method');return function(arg,value){$262.gc();print(this===search&&arg===input&&value===replacement);return record;};}};
                print(String.prototype[name].call(input,search,replacement)===record);print(log.join(','));
                var log=[],receiver={[Symbol.toPrimitive](hint){log.push('input:'+hint);return 'abc';}},search={[Symbol.match]:false,[Symbol.replace]:null,[Symbol.toPrimitive](hint){log.push('search:'+hint);return 'z';}},replacement={[Symbol.toPrimitive](hint){log.push('replacement:'+hint);return 'X';}};
                print(String.prototype[name].call(receiver,search,replacement));print(log.join(','));
                var marker={},replacement={[Symbol.toPrimitive](){throw marker;}};try{String.prototype[name].call('abc','z',replacement);}catch(error){print(error===marker);}
                var reads=0,search={get [Symbol.replace](){reads++;return function(){};}};try{String.prototype[name].call(null,search,'X');}catch(error){print(error instanceof TypeError);}print(reads);
            }
            var methods=0,search={[Symbol.match]:true,flags:'i',get [Symbol.replace](){methods++;return function(){};}};
            try{String.prototype.replaceAll.call('abc',search,'X');}catch(error){print(error instanceof TypeError);}print(methods);
        
// expect: true
// expect: true
// expect: method
// expect: abc
// expect: input:string,search:string,replacement:string
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: true
// expect: is-regexp,flags,method
// expect: abc
// expect: input:string,search:string,replacement:string
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: 0
