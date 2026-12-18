local s = 0
for i = 1, 1000 do s = s + i * i end
print(s, s // 7, s % 7, s / 7 == s // 7)
local f = 0.0
for i = 1, 10 do f = f + 0.1 end
print(f, f == 1.0, string.format("%.10f", f))
