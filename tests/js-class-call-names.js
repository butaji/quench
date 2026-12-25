// A class called without new is named as its source names it, whatever its name property says.
const t=(f)=>{try{f()}catch(e){console.log(e.message)}};
class A{}; t(()=>A()); const B=class{}; t(()=>B()); const C=class D{}; t(()=>C()); t(()=>(class{})()); const o={["k"+1]:class{}, m:class{}}; t(()=>o.k1()); t(()=>o.m());
class N{static name="x"}; t(()=>N()); class M{static name(){}}; t(()=>M()); class S extends A{}; t(()=>S()); class F{constructor(){}}; t(()=>F.call({}));
const sy=Symbol("q"); const p={[sy]:class{}}; t(()=>p[sy]()); class G{x=1}; Object.defineProperty(G,"name",{value:"zz"}); t(()=>G());
let H; H=class{}; t(()=>H()); const [J=class{}]=[]; t(()=>J());
