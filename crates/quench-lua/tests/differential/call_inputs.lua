
        local f = function(x) return "old", x end
        local function replace()
            f = function(x) return "new", x end
            return 42
        end
        print(f((replace())))
        print(f(7))
        local count = 0
        local function receiver()
            count = count + 1
            return setmetatable({id=count}, {__index=function(t, key)
                print("lookup", key, t.id)
                return function(self, ...) print(self.id, ...) end
            end})
        end
        local function pair() print("pair"); return 8, 9 end
        receiver():zero()
        receiver():one((pair()))
        receiver():many(7, pair())
        local function forward(...) return receiver():forward(...) end
        forward("a", nil, "b")
        print(count)
    