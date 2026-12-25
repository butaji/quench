// Changing the case of a text works on four characters at once: every character, every length and every place in a word.
let bad=0;const up=s=>{let r='';for(let i=0;i<s.length;i++){let c=s.charCodeAt(i);r+=c>=97&&c<=122?String.fromCharCode(c-32):s[i]}return r},lo=s=>{let r='';for(let i=0;i<s.length;i++){let c=s.charCodeAt(i);r+=c>=65&&c<=90?String.fromCharCode(c+32):s[i]}return r};
let all='';for(let c=0;c<128;c++)all+=String.fromCharCode(c);
for(let n=0;n<12;n++)for(let i=0;i+n<=128;i++){let s=all.slice(i,i+n);if(s.toUpperCase()!==up(s)||s.toLowerCase()!==lo(s)){bad++}}
for(let c=0;c<128;c++)for(let p=0;p<6;p++){let s='[@`{['.slice(0,p)+all[c]+'{Zz@';if(s.toUpperCase()!==up(s)||s.toLowerCase()!==lo(s))bad++}
console.log(bad,'é ab\u00ffZß'.toUpperCase(),'É ABŸzİ'.toLowerCase(),"x".toUpperCase(),"".toLowerCase());
