local function sum(n)
    local result = 0
    for i=1,n do result = result + 1 end
    return result
end
print(sum(3500001),sum(1048576),sum(1048577))
