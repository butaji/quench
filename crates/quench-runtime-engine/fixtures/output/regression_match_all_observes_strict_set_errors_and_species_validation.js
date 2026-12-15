
            for (var phase of ['create','advance']) {
                var marker={},writes=0;
                function Species() {return {exec() {$262.gc();return {0:''};},get lastIndex() {return 0;},set lastIndex(value) {$262.gc();writes++;if (phase==='create'||writes===2) throw marker;}};}
                var receiver={constructor:{[Symbol.species]:Species},flags:'g',lastIndex:0};
                try {var iterator=RegExp.prototype[Symbol.matchAll].call(receiver,'a');iterator.next();print(false);} catch (error) {print(error===marker);}
                print(writes);
            }
            var reads=0;
            for (var method of [Symbol.matchAll,Symbol.split]) {
                var receiver={constructor:{[Symbol.species]:()=>({})},get flags() {reads++;throw 'flags';}};
                try {RegExp.prototype[method].call(receiver,'a');print(false);} catch (error) {print(error instanceof TypeError);}
            }
            print(reads);
            var matcher={};Object.defineProperty(matcher,'lastIndex',{value:0,writable:false});
            var receiver={constructor:{[Symbol.species]:function(){return matcher;}},flags:'g',lastIndex:0};
            try {RegExp.prototype[Symbol.matchAll].call(receiver,'a');print(false);} catch (error) {print(error instanceof TypeError);}
            for (var flags of ['g','gu','gv','']) {
                var writes=[],matchReads=0;
                function Species() {return {exec() {return {get 0() {matchReads++;return '';}};},get lastIndex() {return 0;},set lastIndex(value) {$262.gc();writes.push(value);}};}
                var receiver={constructor:{[Symbol.species]:Species},flags:flags,lastIndex:0};
                RegExp.prototype[Symbol.matchAll].call(receiver,String.fromCodePoint(128512)).next();
                print(writes.join(',')+':'+matchReads);
            }
            
// expect: true
// expect: 1
// expect: true
// expect: 2
// expect: true
// expect: true
// expect: 0
// expect: true
// expect: 0,1:1
// expect: 0,2:1
// expect: 0,2:1
// expect: 0:0
