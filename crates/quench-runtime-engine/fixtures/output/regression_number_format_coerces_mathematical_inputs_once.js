
            var formatter=new Intl.NumberFormat('en');
            for(var method of ['formatRange','formatRangeToParts']){
                var trace=[];var startCalls=0,endCalls=0;
                var start={[Symbol.toPrimitive](hint){trace.push('start:'+hint);$262.gc();if(startCalls++)throw 'coerced start twice';return '9007199254740993';}};
                var end={[Symbol.toPrimitive](hint){trace.push('end:'+hint);$262.gc();if(endCalls++)throw 'coerced end twice';return '9007199254740994';}};
                var result=formatter[method](start,end);
                print(trace.join(',')==='start:number,end:number');
                print(method==='formatRange'?result==='9,007,199,254,740,993–9,007,199,254,740,994':result.filter(part=>part.source==='startRange'&&part.type==='integer').map(part=>part.value).join('')==='9007199254740993' && result.filter(part=>part.source==='endRange'&&part.type==='integer').map(part=>part.value).join('')==='9007199254740994');
                var touched=false;
                try{formatter[method](Symbol(),{valueOf(){touched=true;return 2;}});print(false);}catch(e){print(e instanceof TypeError && !touched);}
                var thrown={};
                try{formatter[method](NaN,{valueOf(){$262.gc();throw thrown;}});print(false);}catch(e){print(e===thrown);}
            }
            print(formatter.format({[Symbol.toPrimitive](hint){$262.gc();return '9007199254740993';}})==='9,007,199,254,740,993');
            print(formatter.format({valueOf(){$262.gc();return 9007199254740993n;}})==='9,007,199,254,740,993');
            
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
