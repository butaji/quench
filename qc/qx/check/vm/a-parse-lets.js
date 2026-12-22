var N=300;let s=[];for(let i=0;i<N;i++)s.push("let v"+i+"=1;");eval("(function(){"+s.join("")+"})");print("ok")
