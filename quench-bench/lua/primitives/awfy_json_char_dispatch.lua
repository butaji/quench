-- AWFY Json primitive: classify each character by an if/elseif chain of single-character string comparisons.
local passes = tonumber(arg and arg[1]) or 11000
local text = string.rep('{"head":{"requestCounter":4},"operations":[["destroy","w54"],["set",1.5e3]]}', 8)
local classes = {0, 0, 0, 0, 0}
for _ = 1, passes do
    for i = 1, #text do
        local c = text:sub(i, i)
        if c == 'n' then classes[1] = classes[1] + 1
        elseif c == 't' then classes[2] = classes[2] + 1
        elseif c == 'f' then classes[3] = classes[3] + 1
        elseif c == '"' then classes[4] = classes[4] + 1
        elseif c == '[' or c == '{' then classes[5] = classes[5] + 1
        end
    end
end
print(classes[1], classes[2], classes[3], classes[4], classes[5])
