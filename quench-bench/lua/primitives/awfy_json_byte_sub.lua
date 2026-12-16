-- AWFY Json primitive: scan a string one byte at a time with string.sub(i, i) and classify each byte.
local passes = tonumber(arg and arg[1]) or 9000
local text = string.rep('{"head":{"requestCounter":4},"operations":[["destroy","w54"],["set",1.5e3]]}', 8)
local quotes, digits = 0, 0
for _ = 1, passes do
    for i = 1, #text do
        local ch = text:sub(i, i)
        if ch == '"' then quotes = quotes + 1
        elseif ch >= '0' and ch <= '9' then digits = digits + 1 end
    end
end
print(quotes, digits)
