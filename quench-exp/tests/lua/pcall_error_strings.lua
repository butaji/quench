local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

print(E(select(2, pcall(error, "plain", 0))))
print(E(select(2, pcall(function() error("lvl1") end))))
print(E(select(2, pcall(function() error("lvl0", 0) end))))
print(pcall(function() return 1, 2 end))
print(pcall(pcall, error, "x"))
