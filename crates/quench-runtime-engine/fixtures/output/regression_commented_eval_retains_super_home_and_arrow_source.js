
    class B {get value(){return this.marker;}}
    class D extends B {
     constructor(){super();this.marker=42;}
     method(){
      print(eval('/* retained */ super.value'));
      print(eval('super /* between */ .value'));
      print(eval('/* binary */ super.value /* between */ + 1'));
      print(eval('super.value + 2'));
      print(eval('super[/* key */ "v\\u0061lue"]'));
      var arrow=eval('/* leading */ (() => /* retained */ super.value)');
      print(arrow());print(arrow.toString());return arrow;
     }
    }
    class Field extends B {
     x=(() => {try{return eval('/* context */ super.value + arguments');}catch(e){return e instanceof SyntaxError;}})();
    }
    print(new Field().x);
    var arrow=new D().method();
    Object.setPrototypeOf(D.prototype,{get value(){return this.marker+1;}});
    print(arrow());
    try{(0,eval)('/* context */ super.value');}catch(e){print(e instanceof SyntaxError);}
    try{eval('/* context */ super.value');}catch(e){print(e instanceof SyntaxError);}
    
// expect: true
// expect: 42
// expect: 42
// expect: 43
// expect: 44
// expect: 42
// expect: 42
// expect: () => /* retained */ super.value
// expect: 43
// expect: true
// expect: true
