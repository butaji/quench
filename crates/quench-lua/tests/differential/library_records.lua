
        for _,k in ipairs({"string","table","os","io","math","utf8","coroutine","package"}) do
         local v = _G[k]
         assert(v==package.loaded[k] and v==require(k))
         local entries = {}
         for name, value in pairs(v) do
           assert(rawget(v,name) == value)
           entries[name] = value
         end
         assert(next(entries))
         for name, value in pairs(entries) do
           v[name]=nil
           assert(rawget(v,name)==nil)
           v[name]=value
           assert(v[name]==value)
         end
        end
        print(("abc"):upper(), math.min(5,6), string.sub('abcd',2))
    