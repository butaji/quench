local N=200 local function key(h) h=h~(h>>33) h=h*0x9cb4b2f8129337db h=h~(h>>33) h=h*0x4f74430c22a54005 return h~(h>>33) end
local t={} for i=1,N do t[key(i<<20)]=i end print(t[key(5<<20)]==5 and "ok" or "bad")
