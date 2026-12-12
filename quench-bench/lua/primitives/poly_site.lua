local N = tonumber(arg and arg[1]) or 0
local function mk() local v=0 return function() v=v+1 return v end end local cs={} for k=1,10 do cs[k]=mk() end local s=0 for i=1,N do s=cs[i%10+1]() end print(s)
