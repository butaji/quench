local a,b=pcall(string.rep,"ab",1<<62)
local c,d=pcall(string.rep,"x",1<<40,"yy")
local e=pcall(table.concat,setmetatable({},{__len=function()return 1<<62 end}))
print(not a and b:find("too large") and not c and d:find("too large") and not e and "ok" or tostring(b)..tostring(d)..tostring(e))
