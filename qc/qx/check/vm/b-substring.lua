local N=100000 local s=string.rep("x",N) local n=0 for i=1,2 do n=n+#s:sub(2) end print(n==2*N-2 and "ok" or "bad")
