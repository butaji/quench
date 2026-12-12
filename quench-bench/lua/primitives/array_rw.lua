local N = tonumber(arg and arg[1]) or 0
local a={} for i=1,N do a[i]=i end local s=0 for i=1,N do s=(s+a[i])%65536 end print(s)
