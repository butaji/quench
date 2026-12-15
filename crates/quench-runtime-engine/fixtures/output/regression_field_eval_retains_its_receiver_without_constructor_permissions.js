class Holder {
 static f='test';static g=this.f+'262';static h=eval('this.g')+'test';
 static read=eval('()=>this.h');static target=eval('new.target');
 static property=eval('({arguments:1}).arguments');
 static ownArguments=eval('(function(){return arguments.length;})(1,2)');
 static comment=eval('/* arguments */ this.f');
 static strictThis=eval('(function(){return this===undefined;})()');
 field=eval('this');
}
print(Holder.property);print(Holder.ownArguments);print(Holder.comment);print(Holder.strictThis);
print(Holder.h);print(Holder.target===undefined);var item=new Holder();print(item.field===item);
$262.gc();Holder.h='changed';print(Holder.read());
var outer={label:9};function factory(){class Inner {static value=eval('this');}print(Inner.value===Inner);print(this===outer);}factory.call(outer);
class Base {} class Derived extends Base {constructor(){
 try{class Invalid {static value=eval('super()');}}catch(e){print(e instanceof SyntaxError);}
 try{class Escaped {static value=eval("\\u0061rguments");}}catch(e){print(e instanceof SyntaxError);}
 super();
}}new Derived();

// expect: 1
// expect: 2
// expect: test
// expect: true
// expect: test262test
// expect: true
// expect: true
// expect: changed
// expect: true
// expect: true
// expect: true
// expect: true
