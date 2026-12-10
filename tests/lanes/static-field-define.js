// A class field is defined with CreateDataPropertyOrThrow, never [[Set]]: it replaces a
// read-only own `name`/`length` of a class constructor and ignores setters in the prototype chain.
class Named { static name = 'Other'; }
console.log(Named.name);

class Sized { static length = 1; }
console.log(Sized.length);

class Base { set x(v) { throw 1; } }
class Derived extends Base { x = 5; }
const instance = new Derived();
console.log(Object.getOwnPropertyDescriptor(instance, 'x'));
console.log(instance.x);

class Both { static name = 'Other'; static length = 1; }
console.log(Object.getOwnPropertyDescriptor(Both, 'name'));
console.log(Object.getOwnPropertyDescriptor(Both, 'length'));

class StaticBase { static set y(v) { throw 2; } }
class StaticDerived extends StaticBase { static y = 7; }
console.log(Object.getOwnPropertyDescriptor(StaticDerived, 'y'));

class Computed { static ['na' + 'me'] = 'Computed'; }
console.log(Computed.name);
