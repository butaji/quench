-- AWFY Mandelbrot (smarr/are-we-fast-yet 715573ac44d5, benchmarks/Lua), bundled with its modules.
local __modules, __loaded = {}, {bit = bit}
local function require(name)
  local value = __loaded[name]
  if value == nil then
    local load = __modules[name]
    if load == nil then error('module not found: ' .. name) end
    value = load()
    __loaded[name] = value
  end
  return value
end
__modules['benchmark'] = function()
-- This code is derived from the SOM benchmarks, see AUTHORS.md file.
--
-- Copyright (c) 2016 Francois Perrad <francois.perrad@gadz.org>
--
-- Permission is hereby granted, free of charge, to any person obtaining a copy
-- of this software and associated documentation files (the 'Software'), to deal
-- in the Software without restriction, including without limitation the rights
-- to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
-- copies of the Software, and to permit persons to whom the Software is
-- furnished to do so, subject to the following conditions:
--
-- The above copyright notice and this permission notice shall be included in
-- all copies or substantial portions of the Software.
--
-- THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
-- IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
-- FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
-- AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
-- LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
-- OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
-- THE SOFTWARE.

local benchmark = {} do

function benchmark:inner_benchmark_loop (inner_iterations)
    for _ = 1, inner_iterations do
        if not self:verify_result(self:benchmark()) then
            return false
        end
    end
    return true
end

function benchmark:benchmark ()
    error 'subclass_responsibility'
end

function benchmark:verify_result ()
    error 'subclass_responsibility'
end

end

return benchmark
end
__modules['mandelbrot-fn'] = function()
--[[
    The module 'bit' is available with:
      * LuaJIT
      * LuaBitOp extension which is available for:
          * Lua 5.1
          * Lua 5.2
    The module 'bit32' is available with:
      * Lua 5.2
      * Lua 5.3 when compiled with LUA_COMPAT_5_2
    The bitwise operators are added to Lua 5.3 as new lexemes (there causes
    lexical error in older version)
--]]

local bit    = bit32 or require'bit'
local lshift = bit.lshift

local function mandelbrot (size)
    local sum      = 0
    local byte_acc = 0
    local bit_num  = 0

    local y = 0
    while y < size do
        local ci = (2.0 * y / size) - 1.0
        local x  = 0

        while x < size do
            local zrzr = 0.0
            local zizi, zi = 0.0, 0.0
            local cr   = (2.0 * x / size) - 1.5

            local z = 0
            local not_done = true
            local escape = 0
            while not_done and z < 50 do
                local zr = zrzr - zizi + cr
                zi = 2.0 * zr * zi + ci

                -- preserve recalculation
                zrzr = zr * zr
                zizi = zi * zi
                if zrzr + zizi > 4.0 then
                    not_done = false
                    escape   = 1
                end
                z = z + 1
            end

            byte_acc = lshift(byte_acc, 1) + escape
            bit_num = bit_num + 1

            -- Code is very similar for these cases, but using separate blocks
            -- ensures we skip the shifting when it's unnecessary,
            -- which is most cases.
            if bit_num == 8 then
                sum = sum + byte_acc
                byte_acc = 0
                bit_num  = 0
            elseif x == size - 1 then
                byte_acc = lshift(byte_acc, (8 - bit_num))
                sum = sum + byte_acc
                byte_acc = 0
                bit_num  = 0
            end
            x = x + 1
        end
        y = y + 1
    end

    return sum
end

return mandelbrot
end
__modules['mandelbrot-fn-53'] = function()
-- Parse the 5.3 operators only when this module is requested.
return assert(load([==[
--[[
    The module 'bit' is available with:
      * LuaJIT
      * LuaBitOp extension which is available for:
          * Lua 5.1
          * Lua 5.2
    The module 'bit32' is available with:
      * Lua 5.2
      * Lua 5.3 when compiled with LUA_COMPAT_5_2
    The bitwise operators are added to Lua 5.3 as new lexemes (there causes
    lexical error in older version)
--]]

--  Lua 5.3 variant with bitwise operators
local function mandelbrot (size)
    local sum      = 0
    local byte_acc = 0
    local bit_num  = 0

    local y = 0
    while y < size do
        local ci = (2.0 * y / size) - 1.0
        local x  = 0

        while x < size do
            local zrzr = 0.0
            local zizi, zi = 0.0, 0.0
            local cr   = (2.0 * x / size) - 1.5

            local z = 0
            local not_done = true
            local escape = 0
            while not_done and z < 50 do
                local zr = zrzr - zizi + cr
                zi = 2.0 * zr * zi + ci

                -- preserve recalculation
                zrzr = zr * zr
                zizi = zi * zi
                if zrzr + zizi > 4.0 then
                    not_done = false
                    escape   = 1
                end
                z = z + 1
            end

            byte_acc = (byte_acc << 1) + escape
            bit_num = bit_num + 1

            -- Code is very similar for these cases, but using separate blocks
            -- ensures we skip the shifting when it's unnecessary,
            -- which is most cases.
            if bit_num == 8 then
                sum = sum + byte_acc
                byte_acc = 0
                bit_num  = 0
            elseif x == size - 1 then
                byte_acc = byte_acc << (8 - bit_num)
                sum = sum + byte_acc
                byte_acc = 0
                bit_num  = 0
            end
            x = x + 1
        end
        y = y + 1
    end

    return sum
end

return mandelbrot
]==]))()
end
__modules['mandelbrot'] = function()
-- This benchmark is adapted to match the SOM version.
-- Ported on Lua by Francois Perrad <francois.perrad@gadz.org>
--
-- Copyright © 2004-2013 Brent Fulgham
--
-- All rights reserved.
--
-- Redistribution and use in source and binary forms, with or without
-- modification, are permitted provided that the following conditions are met:
--
--   * Redistributions of source code must retain the above copyright notice,
--     this list of conditions and the following disclaimer.
--
--   * Redistributions in binary form must reproduce the above copyright notice,
--     this list of conditions and the following disclaimer in the documentation
--     and/or other materials provided with the distribution.
--
--   * Neither the name of "The Computer Language Benchmarks Game" nor the name
--     of "The Computer Language Shootout Benchmarks" nor the names of its
--     contributors may be used to endorse or promote products derived from this
--     software without specific prior written permission.
--
-- THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
-- AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
-- IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
-- DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE
-- FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
-- DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
-- SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
-- CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
-- OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
-- OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

-- The Computer Language Benchmarks Game
-- http:--benchmarksgame.alioth.debian.org
--
--  contributed by Karl von Laudermann
--  modified by Jeremy Echols
--  modified by Detlef Reichl
--  modified by Joseph LaFata
--  modified by Peter Zotov

-- http:--benchmarksgame.alioth.debian.org/u64q/program.php?test=mandelbrot&lang=yarv&id=3

local mandelbrot = {} do
setmetatable(mandelbrot, {__index = require'benchmark'})

local _mandelbrot
if _VERSION < 'Lua 5.3' then
    _mandelbrot = require 'mandelbrot-fn'
else
    _mandelbrot = require 'mandelbrot-fn-53'
end

function mandelbrot:inner_benchmark_loop (inner_iterations)
    local size = inner_iterations * self.scale
    return self:verify_result(_mandelbrot(size), size)
end

function mandelbrot:verify_result (result, inner_iterations)
    if inner_iterations ==    1 then
        return result == 128
    end
    if inner_iterations ==   30 then
        return result == 13243
    end
    if inner_iterations ==   50 then
        return result == 37233
    end
    if inner_iterations ==   80 then
        return result == 84972
    end
    if inner_iterations ==  130 then
        return result == 232154
    end
    if inner_iterations ==  220 then
        return result == 639352
    end
    if inner_iterations ==  370 then
        return result == 1785368
    end
    if inner_iterations ==  500 then
        return result == 3233055
    end
    if inner_iterations ==  600 then
        return result == 4605659
    end
    if inner_iterations ==  750 then
        return result == 7201862
    end
    if inner_iterations == 1000 then
        return result == 12761391
    end
    if inner_iterations == 1700 then
        return result == 36933170
    end
    if inner_iterations == 2800 then
        return result == 99817673
    end
    print(('No verification result for %d found'):format(inner_iterations))
    print(('Result is: %d'):format(result))
    return false
end

end -- object mandelbrot

return mandelbrot
end
local iterations = tonumber(arg and arg[1]) or 1
local inner = tonumber(arg and arg[2]) or 500
local scale = tonumber(arg and arg[3]) or 1
local bench = require('mandelbrot')
bench.scale = scale
for _ = 1, iterations do
  if not bench:inner_benchmark_loop(inner) then error('Mandelbrot: incorrect result') end
end
print('Mandelbrot ok ' .. iterations)
