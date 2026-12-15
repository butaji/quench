var count=0,events=[];
class Base {constructor(v){events.push('base');this.base=v;}}
class Derived extends Base {
 field=(events.push('field'),++count); #private=(events.push('private'),7);
 read=()=>this.#private;
 constructor(path){if(path===0){super(4);}else if(path===1){(()=>super(4))();}else{(()=>()=>super(4))()();}
 print(this.base);print(this.field);print(this.#private);print(events.join(','));events=[];}
}
var first=new Derived(0),second=new Derived(1),third=new Derived(2);
$262.gc();print(first.read());print(second.read());print(third.read());
class Deferred extends Base {field=++count; constructor(){var init=()=>super(5);return {init};}}
var deferred=new Deferred();$262.gc();var value=deferred.init();print(value.base);print(value.field);
try{deferred.init();}catch(e){print(e instanceof ReferenceError);}print(count);
var attempts=0;
class Throwing extends Base {field=(()=>{attempts++;throw 9;})();constructor(){
 try{(()=>super(8))();}catch(e){print(e);}print(this.base);
 try{super(9);}catch(e){print(e instanceof ReferenceError);}print(this.base);print(attempts);}}
new Throwing();
// expect: 4
// expect: 1
// expect: 7
// expect: base,field,private
// expect: 4
// expect: 2
// expect: 7
// expect: base,field,private
// expect: 4
// expect: 3
// expect: 7
// expect: base,field,private
// expect: 7
// expect: 7
// expect: 7
// expect: 5
// expect: 4
// expect: true
// expect: 4
// expect: 9
// expect: 8
// expect: true
// expect: 8
// expect: 1
