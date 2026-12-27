require "tests.lib.rest" local a = -1.25
local b = 2.75
print(math.floor(a),math.ceil(a),math.floor(b),math.ceil(b))
print(math.floor(-0.0),math.ceil(-0.0))
print(math.floor(9223372036854775808.0),math.ceil(-9223372036854775808.0))
print(math.floor(math.huge),math.ceil(-math.huge))
print(math.floor(math.maxinteger),math.ceil(math.mininteger))
