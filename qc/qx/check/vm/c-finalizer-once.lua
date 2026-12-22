local n=0 for i=1,100000 do setmetatable({},{__gc=function() n=n+1 end}) end for i=1,4 do collectgarbage() end print(n==100000 and "ok" or n)
