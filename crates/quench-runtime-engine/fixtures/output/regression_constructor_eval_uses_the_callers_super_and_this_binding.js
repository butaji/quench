var fields=0,bases=0;
class Base {constructor(v){bases++;this.v=v;}}
class Derived extends Base {
 field=++fields; #private=7;
 constructor(mode,v){
  print(eval('new.target')===Derived);
  try{eval('this');}catch(e){print(e instanceof ReferenceError);}
  if(mode===0){print(eval('super(v); this')===this);}
  else if(mode===1){(()=>eval('super(v)'))();}
  else if(mode===2){eval("eval('super(v)')");}
  else if(mode===3){eval('(()=>super(v))()');}
  else{return {init:eval('()=> {super(v); return this;}')};}
  print(eval('this.v'));print(eval('this.#private'));print(this.field);
 }
 test(){try{eval('super()');}catch(e){print(e instanceof SyntaxError);}}
}
var a=new Derived(0,4);new Derived(1,5);new Derived(2,6);new Derived(3,7);
var deferred=new Derived(4,8);$262.gc();var late=deferred.init();print(late.v);print(late.field);
try{deferred.init();}catch(e){print(e instanceof ReferenceError);}print(fields);print(bases);
a.test();
class Plain {constructor(){try{eval('super()');}catch(e){print(e instanceof SyntaxError);}}}new Plain();
class Invalid extends Base {constructor(){
 try{eval('function nested(){super();}');}catch(e){print(e instanceof SyntaxError);}
 try{(0,eval)('super()');}catch(e){print(e instanceof SyntaxError);}
 try{eval('return 1;');}catch(e){print(e instanceof SyntaxError);}
 super(9);
}}new Invalid();

// expect: true
// expect: true
// expect: true
// expect: 4
// expect: 7
// expect: 1
// expect: true
// expect: true
// expect: 5
// expect: 7
// expect: 2
// expect: true
// expect: true
// expect: 6
// expect: 7
// expect: 3
// expect: true
// expect: true
// expect: 7
// expect: 7
// expect: 4
// expect: true
// expect: true
// expect: 8
// expect: 5
// expect: true
// expect: 5
// expect: 6
// expect: true
// expect: true
// expect: true
// expect: true
// expect: true
