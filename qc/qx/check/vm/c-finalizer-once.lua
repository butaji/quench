local N=100000 local n=0 for i=1,N do setmetatable({},{__gc=function() n=n+1 end}) end for i=1,4 do collectgarbage() end print(n==N and "ok" or n)
