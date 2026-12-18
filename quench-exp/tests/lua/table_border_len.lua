local t = {}
for i = 1, 10 do t[#t + 1] = i end
print(#t)
t[#t] = nil; t[#t] = nil
print(#t)
local h = {1, 2, 3, nil}
print(#h)
print(#{nil}, #{n = 1}, #"")
