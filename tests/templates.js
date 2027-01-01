(function () {
var a=1,b={x:"q"}; console.log(`a${a}b${b.x+`[${a+1}]`}c`, `plain`, ``, `l1
l2\n\${x}`);
function tag(s,...v){ return s.raw.join("|")+v.join(); } console.log(tag`x${1}y\n${2}z`);
})();
