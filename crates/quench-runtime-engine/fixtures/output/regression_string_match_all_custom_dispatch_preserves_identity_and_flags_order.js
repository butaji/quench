
            var log=[],input={[Symbol.toPrimitive](){throw 'coerced';}},record={};
            var pattern={get [Symbol.match](){$262.gc();log.push('is-regexp');return true;},get flags(){$262.gc();log.push('flags');return {[Symbol.toPrimitive](hint){$262.gc();log.push('flags:'+hint);return 'g';}};},get [Symbol.matchAll](){$262.gc();log.push('method');return function(arg){$262.gc();log.push('call');print(this===pattern);print(arg===input);return record;};}};
            print(String.prototype.matchAll.call(input,pattern)===record);print(log.join(','));
            for(var flags of [null,undefined,'i',Symbol()]){
                var reads=0,pattern={[Symbol.match]:true,flags:flags,get [Symbol.matchAll](){reads++;return function(){};}};
                try{String.prototype.matchAll.call(input,pattern);}catch(error){print(error instanceof TypeError);}print(reads);
            }
            var reads=0,pattern={get [Symbol.match](){reads++;return true;}};
            try{String.prototype.matchAll.call(null,pattern);}catch(error){print(error instanceof TypeError);}print(reads);
            var bad={[Symbol.match]:false,[Symbol.matchAll]:42};try{String.prototype.matchAll.call(input,bad);}catch(error){print(error instanceof TypeError);}
            var marker={},throwing={[Symbol.match]:false,[Symbol.matchAll](){throw marker;}};
            try{String.prototype.matchAll.call(input,throwing);}catch(error){print(error===marker);}
        
// expect: true
// expect: true
// expect: true
// expect: is-regexp,flags,flags:string,method,call
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: true
