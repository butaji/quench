(function () {
const g=q=>{let m=1,w=0;while(w){(x=>w);if(0)w=2}return m};console.log(g())
})();
(function () {
const g=q=>{let m=1,w=0;while(w){(x=>w);w=2}return m};console.log(g())
})();
(function () {
const g=q=>{let m=1,w=0;while(w){(x=>w);if(w){}w=2}return m};console.log(g())
})();
(function () {
const g=q=>{let m=1,w=0;{(x=>w);if(w){}w=2}return m};console.log(g())
})();
(function () {
const g=q=>{let m=1,w=0;{(x=>w);{}w=2}return m};console.log(g())
})();
(function () {
function g(q){let m=1,w=0;while(w){(x=>w);if(w){}w=2}return m};console.log(g())
})();
(function () {
const g=q=>{let w=0;while(w){(x=>w);if(w){}w=2}return 1};console.log(g())
})();
(function () {
const g=(q)=>{let m=1,w=0;while(w){(x=>w);if(w){}w=2}return m};console.log(g())
})();
(function () {
const g=q=>{let m=1,w=0;while(w){(x=>w);w=2;if(w){}}return m};console.log(g())
})();
(function () {
function e(s){let r='';for(let i=0;i<2;i++){r+=/b/.test(s)?s[i]:''}return r}console.log(e('bc'))
})();
(function () {
function e(s){let r='';for(let i=0;i<2;i++){r+=/b/.test(s)?s.slice(i):''}return r}console.log(e('bc'))
})();
(function () {
function e(s){let r='';for(var i=0;i<2;i++){r+=/b/.test(s)?s.charAt(i):''}return r}console.log(e('bc'))
})();
(function () {
function e(s){let r='';for(let i=0;i<1;i++){r+=/b/.test(s)?s.charAt(i):''}return r}console.log(e('bc'))
})();
(function () {
function e(s){let r='',i=0;while(i<2){if(/b/.test(s))r+=s.charAt(i);i++}return r}console.log(e('bc'))
})();
(function () {
function e(s){let r='',i=0;while(i<2){/b/.test(s);r+=s.charAt(i);i++}return r}console.log(e('bc'))
})();
(function () {
function e(s){let r='',i=0,q=/b/;while(i<2){r+=q.test(s)?s.charAt(i):'';i++}return r}console.log(e('bc'))
})();
(function () {
function e(s){let i=0;return /b/.test(s)?s.charAt(i):''}console.log(e('bc'))
})();
(function () {
function e(s){let i=1;return /b/.test(s)?s.charAt(i):''}console.log(e('bc'))
})();
(function () {
function e(s){let i=1;return /b/.test(s)?s.charCodeAt(i):''}console.log(e('bc'))
})();
(function () {
function e(s){let i=1;return /b/.test(s)?[s.charAt(i)]:''}console.log(e('bc')[0])
})();
(function () {
function e(s){let i=1;return [/b/.test(s),s.charAt(i)][1]}console.log(e('bc'))
})();
(function () {
function e(s){let i=1;return s.trim()?s.charAt(i):''}console.log(e('bc'))
})();
(function () {
function e(s){let i=1,o={};return o.hasOwnProperty(s)?'':s.charAt(i)}console.log(e('bc'))
})();
(function () {
function e(s,i){let r='';r+=/b/.test(s)?s.slice(i):'';return r}console.log(e('bc',1))
})();
(function () {
function e(s,i,r){while(i<2){r+=/b/.test(s)?s.slice(i):'';i++}return r}console.log(e('bc',1,''))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q.test(s)?s.slice(i):'';i++}return r}console.log(e('bc',1,'',/b/))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q.t(s)?s.slice(i):'';i++}return r}console.log(e('bc',1,'',{t(){return 1}}))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q(s)?s.slice(i):'';i++}return r}console.log(e('bc',1,'',()=>1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(i):'';i++}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q.trim()?s.slice(i):'';i++}return r}console.log(e('bc',1,'','1'))
})();
(function () {
function e(s,i,r,q){while(i<2){if(q.test(s))r=s.slice(i);i++}return r}console.log(e('bc',1,'',/b/))
})();
(function () {
function e(s,i,r,q){while(i<2){q.test(s);r=s.slice(i);i++}return r}console.log(e('bc',1,'',/b/))
})();
(function () {
function e(s,i,r,q){r=q.test(s)?s.slice(i):'';return r}console.log(e('bc',1,'',/b/))
})();
(function () {
function e(s,i,q){return q.test(s)?s.slice(i):''}console.log(e('bc',1,/b/))
})();
(function () {
function e(s,i,q){return q.test(s)?s.slice(i):''}for(let k=0;k<3;k++)console.log(e('bc',1,/b/))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(i):'';i++}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){r=q?s.slice(i):'';i++;return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){r=q?s.slice(i):'';i=4;return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(1):'';i++}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(1):'';i=5}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){i++;r=q?s.slice(1):''}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){i++;r=q&&s.slice(1)}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){i++;r=q?i+1:''}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){i++;r=q?s(i):''}return r}console.log(e(x=>x,1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(i):'';i=i+1}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(i):'';i+=2}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(i):'';q=1;i++}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){if(q)r=s.slice(i);else r='';i++}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){do{r=q?s.slice(i):'';i++}while(i<2);return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(i<2){r=q?s.slice(i):'';i++;q=1}return r}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):'';i++;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){{r=q?s.slice(i):'';i++;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){{r=s.slice(i);i++;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){{r=q?s.slice(i):'';i++;return r}}console.log(e({slice:x=>x},1,'',1))
})();
(function () {
function e(s,i,r,q){{r=q?s.slice(i):'';i=i+1;return r+i}}console.log(e({slice:x=>x},1,'',1))
})();
(function () {
function e(s,i,r,q){{r=q?s.slice(i):'';i=7;return r+i}}console.log(e({slice:x=>x},1,'',1))
})();
(function () {
function e(s,i,r,q){{r=q?s.slice(i,i,i):'';i=i+1;return r+i}}console.log(e({slice:x=>x},1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=s.slice(i);i++;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){if(q)r=s.slice(i);i++;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s(i):'';i++;return r}}console.log(e(x=>x,1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):'';i=1;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):0;i=1;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):i;i=1;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=[q?s.slice(i):'',2];i=1;return r[0]}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=(q?s.slice(i):'')+'z';i=1;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){s=q?s.slice(i):'';i=1;return s}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?'':s.slice(i);i=1;return r}}console.log(e('bc',1,'',0))
})();
(function () {
function e(s,i,r,q){while(1){r=q&&s.slice(i);i=1;return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):'';i=1;s=r+'a';return r+s}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):'';i=1;return [r,1][0]}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(1):'';i=1;return [r,1][0]}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(1):'';return r}}console.log(e('bc',1,'',1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(r):'';i=1;return r+1}}console.log(e('bc',1,1,1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(q):'';i=1;return r+1}}console.log(e('bc',1,1,1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):'';q=1;return r+1}}console.log(e('bc',1,1,1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i):'';i=i;return r+1}}console.log(e('bc',1,1,1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(i,2):'';i=1;return r+1}}console.log(e('bc',1,1,1))
})();
(function () {
function e(s,i,r,q){while(1){r=q?s.slice(7,i):'';i=1;return r+1}}console.log(e('bc',1,1,1))
})();
