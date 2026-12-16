local a, b = tonumber(arg[1]), tonumber(arg[2])
while b ~= 0 do
    a, b = b, a % b
end
print(a)
