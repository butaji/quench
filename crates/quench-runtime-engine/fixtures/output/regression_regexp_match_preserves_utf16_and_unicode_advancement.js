
            for(var flags of ['g','gu','gv']) {
                var writes='',calls=0,hints='';
                var receiver={get flags(){$262.gc();return {[Symbol.toPrimitive](hint){$262.gc();hints+='flags:'+hint+',';return flags;}};},
                    set lastIndex(value){$262.gc();writes+=value+',';},
                    get lastIndex(){$262.gc();return {[Symbol.toPrimitive](hint){$262.gc();hints+='index:'+hint+',';return 0;}};},
                    get exec(){$262.gc();return function(input){$262.gc();if(calls++)return null;return {get 0(){$262.gc();return {[Symbol.toPrimitive](hint){$262.gc();hints+='match:'+hint+',';return '';}};}};};}
                };
                var result=RegExp.prototype[Symbol.match].call(receiver,String.fromCodePoint(128512)+'a');
                print(writes);print(result.length);print(hints);
            }
            var calls=0;
            var receiver={flags:'g',lastIndex:0,exec(input){$262.gc();if(input.charCodeAt(0)!==55296)throw 'input';if(calls++===2)return null;return {get 0(){$262.gc();return String.fromCharCode(55296+calls);}};}};
            var result=RegExp.prototype[Symbol.match].call(receiver,String.fromCharCode(55296,97));
            $262.gc();print(result.length);print(result[0].charCodeAt(0));print(result[1].charCodeAt(0));
        
// expect: 0,1,
// expect: 1
// expect: flags:string,match:string,index:number,
// expect: 0,2,
// expect: 1
// expect: flags:string,match:string,index:number,
// expect: 0,2,
// expect: 1
// expect: flags:string,match:string,index:number,
// expect: 2
// expect: 55297
// expect: 55298
