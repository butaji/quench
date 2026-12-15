
            var dense=[{value:1},undefined,3], first=dense[0];
            print(dense.shift()===first);print(dense.length);print(0 in dense);print(dense[1]);
            function make(){return [1,2,3];}var a=make(),b=make();a.shift();print(JSON.stringify(b));
            var sparse=[,2,3], inherited=Object.create(Array.prototype);
            Object.defineProperty(inherited,'0',{get(){print('inherited-get');return 7;},set(value){print('inherited-set:'+value);},configurable:true});
            Object.setPrototypeOf(sparse,inherited);print(sparse.shift());print(JSON.stringify(sparse));
            var accessor=[1,2,3];Object.defineProperty(accessor,'1',{get(){print('own-get');return 8;},set(value){print('own-set:'+value);},configurable:true});print(accessor.shift());
            var readonly=[1,2,3];Object.defineProperty(readonly,'length',{writable:false});try{readonly.shift()}catch(e){print(e instanceof TypeError);}print(readonly.length);print(readonly[0]);print(readonly[1]);print(2 in readonly);
            var sealed=Object.seal([1,2,3]);try{sealed.shift()}catch(e){print(e instanceof TypeError);}print(JSON.stringify(sealed));
            var frozen=Object.freeze([1,2]);try{frozen.shift()}catch(e){print(e instanceof TypeError);}print(JSON.stringify(frozen));
            print(Array.prototype.shift.call({0:'a',1:'b',length:2}));
            print((function(x,y){var result=Array.prototype.shift.call(arguments);return result+':'+x+':'+y+':'+arguments.length;})(1,2));
        
// expect: true
// expect: 2
// expect: true
// expect: 3
// expect: [1,2,3]
// expect: inherited-get
// expect: inherited-set:2
// expect: 7
// expect: inherited-get
// expect: [7,3]
// expect: own-get
// expect: own-set:3
// expect: 1
// expect: true
// expect: 3
// expect: 2
// expect: 3
// expect: false
// expect: true
// expect: [2,3,3]
// expect: true
// expect: [1,2]
// expect: a
// expect: 1:2:2:1
