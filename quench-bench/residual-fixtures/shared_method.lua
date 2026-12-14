local target = {}
local function read() print("ready") end
local function install(t) t.read = read end
local function setup() install(target) end
setup()
target:read()
