
            var input={[Symbol.toPrimitive](){throw 'coerced';}},record={tag:42};
            for(var name of ['match','search']) {
                var sym=Symbol[name],pattern={get [sym](){$262.gc();return function(arg){$262.gc();print(this===pattern);print(arg===input);return record;};}};
                print(String.prototype[name].call(input,pattern)===record);
                var primitiveReads=0;
                for(var pair of [[Number.prototype,1],[String.prototype,'a'],[Boolean.prototype,true],[BigInt.prototype,1n],[Symbol.prototype,Symbol()]]) {
                    Object.defineProperty(pair[0],sym,{configurable:true,get(){primitiveReads++;throw 'primitive-hook';}});
                    var conversions=0,plainInput={[Symbol.toPrimitive](){conversions++;return 'a1true';}};
                    try{var value=String.prototype[name].call(plainInput,pair[1]);print(name==='match'?value!==null:value>=0);}catch(error){print(error instanceof TypeError&&typeof pair[1]==='symbol');}
                    print(conversions===1);delete pair[0][sym];
                }
                print(primitiveReads);
                var reads=0,pattern={get [sym](){reads++;return function(){return 42;};}};
                try{String.prototype[name].call(null,pattern);}catch(error){print(error instanceof TypeError);}print(reads);
                var bad={[sym]:42};try{String.prototype[name].call(input,bad);}catch(error){print(error instanceof TypeError);}
            }
        
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
