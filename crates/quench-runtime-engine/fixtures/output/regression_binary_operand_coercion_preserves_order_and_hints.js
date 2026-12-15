
            var events=[];
            var left={[Symbol.toPrimitive](hint) {events.push('left:'+hint);return 41;}};
            var right={[Symbol.toPrimitive](hint) {events.push('right:'+hint);$262.gc();return 1;}};
            print(left+right);print(events.join(','));events=[];
            print(left-right);print(events.join(','));events=[];
            print(left<right);print(events.join(','));
            
// expect: 42
// expect: left:default,right:default
// expect: 40
// expect: left:number,right:number
// expect: false
// expect: left:number,right:number
