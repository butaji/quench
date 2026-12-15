
            var reads=0,writes=0,record={get 0(){reads++;throw 'read';}};
            var receiver={flags:'',set lastIndex(v){writes++;},exec(){return record;}};
            print(RegExp.prototype[Symbol.match].call(receiver,'a')===record);print(reads);print(writes);
            var empty={flags:'g',lastIndex:3,exec(){return null;}};
            print(RegExp.prototype[Symbol.match].call(empty,'a')===null);print(empty.lastIndex);
            var count=0,readonly={flags:'g',exec(){count++;return null;}};
            Object.defineProperty(readonly,'lastIndex',{value:0,writable:false});
            try{RegExp.prototype[Symbol.match].call(readonly,'a');}catch(error){print(error instanceof TypeError);}print(count);
            var marker={},throwing={get flags(){throw marker;}};
            try{RegExp.prototype[Symbol.match].call(throwing,'a');}catch(error){print(error===marker);}
            var symbol={flags:'g',lastIndex:0,exec(){return {0:Symbol()};}};
            try{RegExp.prototype[Symbol.match].call(symbol,'a');}catch(error){print(error instanceof TypeError);}
            var setterCalls=0;
            Object.defineProperty(Array.prototype,'0',{configurable:true,set(value){setterCalls++;}});
            var result=RegExp.prototype[Symbol.match].call(/a/g,'a');
            var descriptor=Object.getOwnPropertyDescriptor(result,'0');
            delete Array.prototype[0];
            print(setterCalls);print(descriptor.value);print(descriptor.writable&&descriptor.enumerable&&descriptor.configurable);
        
// expect: true
// expect: 0
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: 0
// expect: true
// expect: true
// expect: 0
// expect: a
// expect: true
