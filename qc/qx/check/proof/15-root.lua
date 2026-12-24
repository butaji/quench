local function root(x, n) if n < 1 then return x end return root(0.5 * (x + 2.0 / x), n - 1) end
print(root(1.0, 30))
