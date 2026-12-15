
            var wrapper=Object.create(Intl.NumberFormat.prototype);Intl.NumberFormat.call(wrapper);
            var symbol=Object.getOwnPropertySymbols(wrapper)[0];
            var formatter=new Intl.NumberFormat('en',{style:'percent'});
            var bound=formatter.format;
            print(Intl.NumberFormat.call(formatter,'fr')===formatter && formatter.format===bound && formatter.format(1)==='100%');
            formatter=new Intl.NumberFormat('en',{style:'percent'});
            Object.defineProperty(formatter,symbol,{get(){throw 'read actual formatter fallback';}});
            print(formatter.format(1)==='100%' && formatter.resolvedOptions().style==='percent');
            var reads=0;
            var fresh=Object.create(Intl.NumberFormat.prototype);
            Object.defineProperty(fresh,symbol,{get(){reads++;$262.gc();return new Intl.NumberFormat('en',{style:'percent'});}});
            var getter=Object.getOwnPropertyDescriptor(Intl.NumberFormat.prototype,'format').get;
            print(getter.call(fresh)(1)==='100%' && reads===1);
            print(Intl.NumberFormat.prototype.resolvedOptions.call(fresh).style==='percent' && reads===2);
            for(var name of ['formatToParts','formatRange','formatRangeToParts']){
                var touched=false;
                try{Intl.NumberFormat.prototype[name].call(fresh,{valueOf(){touched=true;return 1;}},2);print(false);}catch(e){print(e instanceof TypeError && !touched && reads===2);}
            }
            var plain={};Object.defineProperty(plain,symbol,{get(){throw 'read non-instance fallback';}});
            try{getter.call(plain);print(false);}catch(e){print(e instanceof TypeError);}
            var foreign=$262.createRealm().global;
            var foreignWrapper=Object.create(foreign.Intl.NumberFormat.prototype);foreign.Intl.NumberFormat.call(foreignWrapper);
            print(Intl.NumberFormat.call(foreignWrapper)!==foreignWrapper);
            try{getter.call(foreignWrapper);print(false);}catch(e){print(e instanceof TypeError);}
            var other=new foreign.Intl.NumberFormat('en');
            print(getter.call(other)(1)==='1');
            print(Object.getPrototypeOf(foreign.Intl.NumberFormat.prototype.resolvedOptions.call(formatter))===foreign.Object.prototype);
            for(var name of ['formatToParts','formatRangeToParts']){
                var parts=foreign.Intl.NumberFormat.prototype[name].call(formatter,1,2);
                print(Object.getPrototypeOf(parts)===foreign.Array.prototype && parts.every(part=>Object.getPrototypeOf(part)===foreign.Object.prototype));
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
// expect: true
