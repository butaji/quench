let s=[];for(let i=0;i<16000;i++)s.push("let v"+i+"=1;");eval("(function(){"+s.join("")+"})");print("ok")
