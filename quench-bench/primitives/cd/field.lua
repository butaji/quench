local receiver={}
receiver.limit=arg[2] and 999998 or 1000003
local n=arg[1] and 2000000 or 0
local total=0
for i=1,n do
    if i < receiver.limit then total=total ~ i end
end
print(total)
