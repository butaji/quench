local n=0 for i=1,20000 do n=n+load("return "..i)() end print(n==200010000 and "ok" or n)
