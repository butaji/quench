var events=[];
    class Base {
     get value(){events.push('get:'+this.tag);return this.count;}
     set value(v){events.push('set:'+this.tag);this.count=v;}
     get method(){events.push('method:'+this.tag);return function(v){events.push('call:'+this.tag);return this.count+v;};}
    }
    class Derived extends Base {
     constructor(){super();this.tag='D';this.count=3;}
     test(){
      print(super.value);print(super.method(4));print(super['method'](5));
      print(super.value++);print(++super['value']);print(this.count);
      print(events.join('|'));
     }
    }
    new Derived().test();
    var key=Symbol('key');
    class SymbolBase {get [key](){return this.count;}set [key](v){this.count=v;}}
    class SymbolDerived extends SymbolBase {constructor(){super();this.count=8n;}test(){print(super[key]++ === 8n);print(++super[key] === 10n);print(this.count === 10n);}}
    new SymbolDerived().test();
    class StaticBase {static get value(){return this.count;}}
    class StaticDerived extends StaticBase {static count=12;static test(){print(super.value);}}
    StaticDerived.test();
    var home={get value(){return this.count;},set value(v){this.count=v;}};
    var object={count:20,__proto__:home,test(){print(super.value++);print(this.count);}};object.test();
// expect: 3
// expect: 7
// expect: 8
// expect: 3
// expect: 5
// expect: 5
// expect: get:D|method:D|call:D|method:D|call:D|get:D|set:D|get:D|set:D
// expect: true
// expect: true
// expect: true
// expect: 12
// expect: 20
// expect: 21
