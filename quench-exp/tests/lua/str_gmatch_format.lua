for w in string.gmatch("one two three", "%a+") do io.write(w, ";") end
print()
for k, v in string.gmatch("a=1, b=2", "(%w+)=(%w+)") do io.write(k, v, " ") end
print()
print(string.format("%5.2f|%-5d|%05d|%x|%X|%o", 3.14159, 42, 42, 255, 255, 8))
print(string.format("%s|%q|%%", "hi", "a\nb\"c"), string.format("%g %g", 1e20, 0.5))
print(string.format("%10s|%-10s|", "r", "l"), string.format("%c%c", 76, 117))
