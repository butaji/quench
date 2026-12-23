--@license

local sieve = {} do
setmetatable(sieve, {__index = require'benchmark'})

function sieve:benchmark ()
    local size = 5000 * self.scale
    local flags = {}
    for i = 1, size do
        flags[i] = true
    end
    return self.sieve(flags, size)
end

function sieve:verify_result (result)
    return result == 669
end

function sieve.sieve (flags, size)
    local prime_count = 0
    for i = 2, size do
        if flags[i - 1] then
            prime_count = prime_count + 1
            local k = i + i
            while k <= size do
                flags[k - 1] = false
                k = k + i
            end
        end
    end
    return prime_count
end

end -- object sieve

return sieve
