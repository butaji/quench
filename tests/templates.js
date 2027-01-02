(function () {
var a=1,b={x:"q"}; console.log(`a${a}b${b.x+`[${a+1}]`}c`, `plain`, ``, `l1
l2\n\${x}`);
function tag(s,...v){ return s.raw.join("|")+v.join(); } console.log(tag`x${1}y\n${2}z`);
})();
console.log(`a${42}b`,``, `A${1 + 2}${4}`, `8` / 2);
console.log(`a${`b${3}c`}d`, `${null}${false}${undefined}`);
console.log(`line
two`.length, `\` \${`, `\t\n`.length);
var extra = 10;
function example(a) {return `v=${a+extra} ${this.x} ${arguments[0]}`; }
console.log(example.call({x:4}, 3));
var id = 0; console.log(`${id++, id++} ${++id}`,id);
console.log(`${({x:1}).x} ${/[)]/.source}`);
var fromTemplate = (a = `8${""}` / 2, b = `${/=>/.source}`) => a + b;
console.log(fromTemplate(), fromTemplate(2));
console.log(`🚀${"abc"}`.startsWith("a", 2));
