
            function units(text){var result=[];for(var i=0;i<text.length;i++)result.push(text.charCodeAt(i));return result.join(',');}
            var text={[Symbol.toPrimitive](hint){$262.gc();if(hint!=='string')throw 'hint';return '\ud800';}};
            print(units(''.concat(text)));print(('\ud800a').indexOf(text));
            print(units('x'.anchor(text)));
            var json={[Symbol.toPrimitive](hint){$262.gc();return '"\ud800"';}};print(units(JSON.parse(json)));
        
// expect: 55296
// expect: 0
// expect: 60,97,32,110,97,109,101,61,34,55296,34,62,120,60,47,97,62
// expect: 55296
