local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

print(pcall(function() for i = 1, 2, 0 do end end))
print(E(select(2, pcall(function() for i = 1, "x" do end end))))
for i = 1, 3 do local j = i; i = i * 10; io.write(i, ",", j, " ") end print()
