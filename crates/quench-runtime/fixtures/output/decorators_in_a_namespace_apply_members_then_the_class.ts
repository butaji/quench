// A namespace's exported class is published on its object after its decorations; a
// method's parameter decorators apply before its method decorators; an accessor and a
// static field are decorated by key, instance members before statics, then the class.
const log: string[] = [];
function track(name: string) { return (target: any, key?: any, desc?: any) => { log.push(name + ":" + String(key)); }; }
function cls(name: string) { return (target: any) => { log.push(name + ":class"); }; }
namespace N {
    @cls("K") export class K {
        @track("m") m(@track("p") a: number) {}
        @track("acc") accessor v = 1;
        @track("f") static s = 1;
    }
}
console.log(log.join(","), typeof N.K, N.K.name);
// expect: p:m,m:m,acc:v,f:s,K:class function K
