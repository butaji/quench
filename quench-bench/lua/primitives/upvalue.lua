local N = tonumber(arg and arg[1]) or 0
local function mk() local v=0 return function() v=(v+1)%65536 return v end end local c=mk() local s=0 for i=1,N do s=c() end print(s)
