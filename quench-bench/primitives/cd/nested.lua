local function each(f,x) return f(x) end
local function visit(f,x) return f(x) end
local function inner(self,x)
    return each(function(i) return self.limit+i end,x)
end
local function handle(self,x)
    local a=visit(function(i) return self.limit-i end,x)
    local b=inner(self,x)
    return a+b
end
local function value(i) return i+1 end
local function round(n)
    local receiver={}
    receiver.limit=n
    local total=0
    for i=1,3 do
        local current=handle(receiver,value(i))
        total=total+current
    end
    return total
end
local total=0
for n=1,(arg[2] and (arg[3] and 18000 or 0) or (arg[1] and 9 or 3)) do total=total+round(n) end
print(total)
