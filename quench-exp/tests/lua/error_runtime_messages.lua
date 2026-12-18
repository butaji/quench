local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

local t = nil
print(E(select(2, pcall(function() return t.x end))))
print(E(select(2, pcall(function() return 1 + {} end))))
print(E(select(2, pcall(function() return #5 end))))
print(E(select(2, pcall(function() local s = "x"; return s() end))))
print(E(select(2, pcall(function() return 1 < {} end))))
print(E(select(2, pcall(function() undefinedfn() end))))
