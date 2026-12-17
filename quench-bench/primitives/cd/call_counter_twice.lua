local n = arg[1] and 5 or 3
local v={storage={},last=n};
local function step(v) v.last=v.last+1; end
step(v);
step(v);
print(v.last);
