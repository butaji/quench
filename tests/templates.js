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
