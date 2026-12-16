local function each(callback,value)
    return callback(value)
end
local function test(receiver,i)
    return each(function(value)
        return value<receiver.limit
    end,i)
end
local receiver={}
receiver.limit=arg[2] and 999998 or 1000003
local n=arg[1] and 2000000 or 0
local total=0
for i=1,n do
    if test(receiver,i) then total=total ~ i end
end
print(total)
