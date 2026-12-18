local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

print(xpcall(function() error("bad") end, function(m) return "handled: " .. E(m) end))
print(xpcall(function(a, b) return a + b end, print, 2, 3))
print(select("#", xpcall(error, function(m) return m end, "z")))
