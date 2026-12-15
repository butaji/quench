
        local log = {}
        local function mk(id, ret_err)
            return setmetatable({}, { __close = function(_, err)
                log[#log + 1] = id .. ":" .. tostring(err ~= nil)
                if ret_err then error("close_" .. id, 0) end
            end })
        end
        local function f()
            local a <const> = 42
            local c1 <close> = mk("c1", false)
            local c2 <close> = mk("c2", false)
            local function ret() return a, 99 end
            return ret()
        end
        local r1, r2 = f()
        local ok = pcall(function()
            local c3 <close> = mk("c3", true)
            error("body", 0)
        end)
        print(r1, r2, ok, table.concat(log, ","))
    