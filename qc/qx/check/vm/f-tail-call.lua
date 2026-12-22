local function f(n) if n==0 then return "ok" end return f(n-1) end print(f(5000000))
