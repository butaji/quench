
            var trace=[];
            function item(){return {toString(){trace.push('item-string');$262.gc();return '\udfff';}};}
            Object.defineProperty(Number.prototype,'length',{configurable:true,get(){trace.push('length');$262.gc();return 2;}});
            Object.defineProperty(Number.prototype,'0',{configurable:true,get(){trace.push('index:0');$262.gc();return item();}});
            Object.defineProperty(Number.prototype,'1',{configurable:true,get(){trace.push('index:1');$262.gc();return 'B';}});
            var separator={toString(){trace.push('separator');$262.gc();return '\ud800';}};
            var result=Array.prototype.join.call(7,separator);
            print(result.length===3 && result.charCodeAt(0)===57343 && result.charCodeAt(1)===55296 && result.charCodeAt(2)===66);
            print(trace.join(',')==='length,separator,index:0,item-string,index:1');
            var thrown={};
            try{Array.prototype.join.call(7,{toString(){$262.gc();throw thrown;}});print(false);}catch(e){print(e===thrown);}
            print(['\ud800',null,undefined,'\udfff'].join('\udfff')==='\ud800\udfff\udfff\udfff\udfff');
            
// expect: true
// expect: true
// expect: true
// expect: true
