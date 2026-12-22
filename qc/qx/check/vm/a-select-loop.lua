local function f(...) local n=0 for i=1,select("#",...) do n=n+(select(i,...)) end return n end
local t={} for i=1,20000 do t[i]=1 end print(f(table.unpack(t))==20000 and "ok" or "bad")
