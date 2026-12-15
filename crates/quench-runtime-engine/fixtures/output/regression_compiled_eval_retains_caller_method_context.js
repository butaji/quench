var events=[];
    class Base {
     method(v){events.push('method:'+this.tag);return this.count+v;}
     get value(){events.push('get:'+this.tag);return this.count;}
     set value(v){events.push('set:'+this.tag);this.count=v;}
    }
    class Derived extends Base {
     #hidden=11;
     constructor(){super();this.count=3;this.tag='D';}
     original(){return this.#hidden;}
     test(v){let local=2;
      print(eval('super.method(v+local)'));
      print(eval('super.value++; super.value'));
      print(eval('var retained=7; super.value + retained'));
      try{eval('retained');}catch(e){print(e instanceof ReferenceError);}
      print(eval('var n=this.#hidden; super.value+n'));
      print(eval('eval("super.value")'));
      print(eval('eval("this.#hidden")'));
      var Inner=eval('(class extends Derived {#hidden=22;read(){return this.#hidden;} })');
      var inner=new Inner();print(inner.read());print(inner.original());
      print(eval('(function f(){ /* exact */ return 1; })').toString());
      try{eval('return 1;');}catch(e){print(e instanceof SyntaxError);}
      return eval('(()=> /* retained */ super.value)');
     }
    }
    var instance=new Derived();var read=instance.test(4);print(read());print(read.toString());
    Object.setPrototypeOf(Derived.prototype,{get value(){return this.count+20;}});print(read());
    var home={get value(){return this.count;}};
    var object={count:2,__proto__:home,test(){
     print(eval('var leaked=5; super.value+leaked'));print(eval('leaked'));
     print(eval('with({x:3}){super.value+x}'));
     return eval('() => super.value');
    }};
    var objectRead=object.test();object.count=9;print(objectRead());
    try{(0,eval)('super.value');}catch(e){print(e instanceof SyntaxError);}
    
// expect: 9
// expect: 4
// expect: 11
// expect: true
// expect: 15
// expect: 4
// expect: 11
// expect: 22
// expect: 11
// expect: function f(){ /* exact */ return 1; }
// expect: true
// expect: 4
// expect: ()=> /* retained */ super.value
// expect: 24
// expect: 7
// expect: 5
// expect: 5
// expect: 9
// expect: true
