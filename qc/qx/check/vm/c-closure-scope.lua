local N=25 local keep,x={},"x" for i=1,20 do x=x..x end for i=1,N do local big=x..i local n=#big keep[i]=function() return n end end print(keep[1]()==1048577 and "ok" or "bad")
