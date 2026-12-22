local s=string.rep("x",16000000) local n=0 for i=1,2 do n=n+#s:sub(2) end print(n==31999998 and "ok" or "bad")
