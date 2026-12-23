import postcss from "postcss";
let css = ""; for (let i = 0; i < 60; i++) css += `.c${i} > a:hover, #id${i} { color: rgb(${i}, 2, 3); margin: 0 ${i}px; /* note */ background: url("x${i}.png") }\n@media (min-width: ${i}px) { .m${i} { display: flex } }\n`;
export default () => { const root = postcss.parse(css); let n = 0; root.walkDecls(d => { n++; if (d.prop === "color") d.value = "red"; }); return n * 100000 + root.toString().length; };
