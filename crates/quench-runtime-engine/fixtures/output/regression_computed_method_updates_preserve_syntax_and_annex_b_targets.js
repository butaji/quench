var i=0;var first={["m"+ ++i](){return 1;}};print(first.m1());print(i);
var j=0;var second={["m"+j++](){return 2;}};print(second.m0());print(j);
var k=0;var third={[++k](){return 3;}};print(third[1]());
var n=0;class C{["m"+ ++n](){return 4;}}print(new C().m1());
var g=0;var getter={get ["m"+ ++g](){return 5;}};print(getter.m1);
var p=0;var setter={set ["m"+ ++p](value){this.saved=value;}};setter.m1=6;print(setter.saved);
var c=0;var closure={[++c](value=7){return ()=>value;}};print(closure[1]()());
print(first.m1.toString());
var calls=0;function target(){calls++;return 7;}
for(var code of ['target()=3','target()+=3','++target()','target()++']){
 try{eval(code);print('accepted');}catch(e){print(e instanceof ReferenceError);}
 print(calls);
}
for(var code of ['target() ||= 3','target?.()=3']){
 try{Function(code);print('accepted');}catch(e){print(e instanceof SyntaxError);}
}

// expect: 1
// expect: 1
// expect: 2
// expect: 1
// expect: 3
// expect: 4
// expect: 5
// expect: 6
// expect: 7
// expect: ["m"+ ++i](){return 1;}
// expect: true
// expect: 1
// expect: true
// expect: 2
// expect: true
// expect: 3
// expect: true
// expect: 4
// expect: true
// expect: true
