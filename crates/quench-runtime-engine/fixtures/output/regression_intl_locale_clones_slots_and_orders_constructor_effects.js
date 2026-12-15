
            var original=new Intl.Locale('en-US');
            original.toString=function(){throw 'stringified existing Locale';};
            original[Symbol.toPrimitive]=function(){throw 'coerced existing Locale';};
            print(new Intl.Locale(original).toString());
            print(Intl.getCanonicalLocales([original]).join(','));
            var trace=[];
            var tag={toString(){trace.push('tag');$262.gc();return 'en';}};
            var options={get language(){trace.push('language');$262.gc();return 'fr';}};
            var target=new Proxy(function(){},{get(value,key){if(key==='prototype'){trace.push('prototype');$262.gc();return {marker:'kept'};}return Reflect.get(value,key);}});
            var value=Reflect.construct(Intl.Locale,[tag,options],target);
            print(trace.join(','));
            print(Object.getPrototypeOf(value).marker);
            print(Intl.Locale.prototype.toString.call(value));
            var record=Proxy.revocable(function(){},{get(value,key){if(key==='prototype'){record.revoke();return {marker:'revoked'};}return Reflect.get(value,key);}});
            print(Object.getPrototypeOf(Reflect.construct(Intl.Locale,['en'],record.proxy)).marker);
            try{new Intl.Locale('bad_locale',null);print(false);}catch(e){print(e instanceof TypeError);}
            try{new Intl.Locale('bad_locale',{get language(){throw 'read invalid tag options';}});print(false);}catch(e){print(e instanceof RangeError);}
            var thrown={};
            try{Reflect.construct(Intl.Locale,[],new Proxy(function(){},{get(){throw thrown;}}));print(false);}catch(e){print(e===thrown);}
            for(var prototype of [function(){},new Proxy({},{}),[]]) {
                var target=new Proxy(function(){},{get(value,key){return key==='prototype'?prototype:Reflect.get(value,key);}});
                print(Object.getPrototypeOf(Reflect.construct(Intl.Locale,['en'],target))===prototype);
            }
            var foreign=$262.createRealm().global;
            var target=foreign.Function('');target.prototype=undefined;
            print(Object.getPrototypeOf(Reflect.construct(Intl.Locale,['en'],target))===foreign.Intl.Locale.prototype);
            var foreignLocale=new foreign.Intl.Locale('de');foreignLocale.toString=function(){throw 'foreign toString';};
            print(new Intl.Locale(foreignLocale).toString());
            
// expect: en-US
// expect: en-US
// expect: prototype,tag,language
// expect: kept
// expect: fr
// expect: revoked
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: de
