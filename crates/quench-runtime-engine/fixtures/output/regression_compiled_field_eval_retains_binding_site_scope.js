{
 class C {
  static field=eval("C");
  static read=eval("()=>C");
  static write=eval("()=>{try{C=1;}catch(e){return e instanceof TypeError;}}");
 }
 print(C.field===C);var Saved=C;C=null;$262.gc();print(Saved.read()===Saved);print(Saved.write());
}
{
 let C=class Inner {
  static field=eval("Inner");
  static read=eval("()=>Inner");
 };
 print(C.field===C);var Named=C;C=null;$262.gc();print(Named.read()===Named);
}
try{let C=class {static field=eval("C");};}catch(e){print(e instanceof ReferenceError);}
function make(value){let outer=value;class C {static read=eval("()=>[C,outer]");}return C;}
var first=make(7),second=make(9);$262.gc();print(first.read()[0]===first);print(first.read()[1]);print(second.read()[0]===second);print(second.read()[1]);
{
 class C {field=eval("C");read=eval("()=>C");}
 var instance=new C();var InstanceClass=C;C=null;$262.gc();print(instance.field===InstanceClass);print(instance.read()===InstanceClass);
}

// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
// expect: 7
// expect: true
// expect: 9
// expect: true
// expect: true
