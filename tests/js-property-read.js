function read(o) { return o.x; }
function check(o, expected) {
  if (read(o) !== expected) throw new Error("incorrect property value");
}
const proto = {x: 2};
const obj = Object.create(proto);
check(obj, 2);
check(obj, 2);
proto.x = 3;
check(obj, 3);
obj.x = 4;
check(obj, 4);
delete obj.x;
check(obj, 3);

Object.defineProperty(proto, "x", {
  get() { return this.y; },
  configurable: true
});
obj.y = 5;
check(obj, 5);
obj.y = 6;
check(obj, 6);
delete proto.x;
check(obj, undefined);
Object.setPrototypeOf(obj, {x: 7});
check(obj, 7);
check(new Proxy(obj, {get() { return 8; }}), 8);
const grandparent = {x: 9};
const parent = Object.create(grandparent);
const leaf = Object.create(parent);
check(leaf, 9);
check(leaf, 9);
parent.x = 10;
check(leaf, 10);
delete parent.x;
check(leaf, 9);
Object.defineProperty(grandparent, "x", {
  get() { return this.y; },
  configurable: true
});
leaf.y = 11;
check(leaf, 11);
if (leaf.x !== 11) throw Error("inherited receiver");
let order = "";
const methodReceiver = Object.create({
  get invoke() {
    if (this !== methodReceiver) throw Error("getter receiver");
    order += "g";
    return function (arg) {
      if (this !== methodReceiver || arg !== 7) throw Error("method receiver");
      order += "m";
    };
  }
});
function receiver() { order += "r"; return methodReceiver; }
receiver().invoke((order += "a", 7));
if (order !== "rgam") throw Error("method evaluation order");
let gets = 0;
const watched = new Proxy({}, {
  get(target, key, recv) {
    if (key !== "invoke" || recv !== watched) throw Error("proxy receiver");
    gets++;
    return function () { return this; };
  }
});
if (watched?.invoke() !== watched || gets !== 1) throw Error("optional call");
for (let i = 0; i < 2; i++) {
  if (watched.invoke() !== watched || gets !== i + 2) throw Error("repeated call");
}
Object.setPrototypeOf(parent, {x: 12});
check(leaf, 12);
check(3, undefined);
check("abc", undefined);
Object.defineProperty(Number.prototype, "x", {
  configurable: true,
  get() { "use strict"; return this; }
});
if ((3).x !== 3) throw Error("primitive receiver");
check(3, 3);
check(leaf, 12);
check(4, 4);
delete Number.prototype.x;
check(4, undefined);
let caught = false;
try { read(null); } catch (e) { caught = e instanceof TypeError; }
if (!caught) throw new Error("missing null receiver error");
const base = Object.getPrototypeOf(globalThis);
const inherited = Object.create(base);
Object.defineProperty(inherited, "inheritedGlobal", {
  get() { return this === globalThis ? 17 : 0; }
});
Object.setPrototypeOf(globalThis, inherited);
if (inheritedGlobal !== 17) throw Error("global receiver");
Object.setPrototypeOf(globalThis, base);
if (typeof inheritedGlobal !== "undefined") throw Error("inherited global survived removal");
console.log("property reads ok");
(function ownAccessors() {
class A{constructor(){this.x=1;} get g(){return this.x+1} set g(v){this.x=v} static get s(){return 's'}}
var a=new A; console.log(a.g); a.g=5; console.log(a.g, A.s, a.x);
var o={v:3,get p(){return this.v},set p(q){this.v=q*2}}; o.p=4; console.log(o.p, JSON.stringify(o), Object.keys(o));
var d=Object.getOwnPropertyDescriptor(o,'p'); console.log(typeof d.get, typeof d.set, d.enumerable, d.configurable, 'value' in d);
Object.defineProperty(o,'p',{value:7}); console.log(o.p, JSON.stringify(Object.getOwnPropertyDescriptor(o,'p')));
Object.defineProperty(o,'v',{get(){return 'G'}}); console.log(o.v); try{'use strict';o.v=1}catch(e){console.log(e)} console.log(o.v);
Object.defineProperty(o,'v',{get(){return 'H'}}); console.log(o.v);
function rd(x){return x.k} var os=[]; for(let i=0;i<5;i++){let q={};Object.defineProperty(q,'k',{get(){return i},configurable:true});os.push(q)} console.log(os.map(rd));
console.log(Object.entries(Object.getOwnPropertyDescriptors(os[1])).length, {...os[2]}.k, Object.assign({},{get z(){return 9}}).z);
for(let i=0;i<40;i++) os[3]['n'+i]=i; console.log(rd(os[3]), os[3].n39); delete os[4].k; console.log(rd(os[4]));
Object.freeze(o); console.log(Object.isFrozen(o), o.v, o.p, o.hasOwnProperty('v'), o.propertyIsEnumerable('v'));
})();
