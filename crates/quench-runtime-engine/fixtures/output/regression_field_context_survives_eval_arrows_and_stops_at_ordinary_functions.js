class Base {get value(){return 5;}}
class Static {
 static direct=eval('()=>eval("arguments")');
 static nested=eval('()=>eval(`eval("arguments")`)');
 static normal=eval('(function(){return eval("arguments.length");})');
 static fromNormal=eval('(function(v){return ()=>eval("arguments[0]");})(13)');
 static receiver=eval('()=>eval("this")');
 static target=eval('()=>eval("new.target")');
}
class Instance extends Base {
 #hidden=21;
 direct=eval('()=>eval("arguments")');
 nested=eval('()=>eval(`eval("arguments")`)');
 normal=eval('(function(){return eval("arguments.length");})');
 fromNormal=eval('(function(v){return ()=>eval("arguments[0]");})(17)');
 privateRead=eval('()=>eval("this.#hidden")');
 superRead=eval('()=>eval("super.value")');
 receiver=eval('()=>eval("this")');
 target=eval('()=>eval("new.target")');
 invalidSuper=eval('()=>eval("super()")');
}
var instance=new Instance();$262.gc();
for(var read of [Static.direct,Static.nested,instance.direct,instance.nested]){
 try{read();print('accepted');}catch(e){print(e instanceof SyntaxError);}
}
print(Static.normal(1,2));print(Static.fromNormal());print(Static.receiver()===Static);print(Static.target()===undefined);
print(instance.normal(1,2,3));print(instance.fromNormal());print(instance.privateRead());print(instance.superRead());print(instance.receiver()===instance);print(instance.target()===undefined);
try{instance.invalidSuper();}catch(e){print(e instanceof SyntaxError);}

// expect: true
// expect: true
// expect: true
// expect: true
// expect: 2
// expect: 13
// expect: true
// expect: true
// expect: 3
// expect: 17
// expect: 21
// expect: 5
// expect: true
// expect: true
// expect: true
