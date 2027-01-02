// `undefined` put behind the last item makes an array longer, also where it is what was just read there.
var l = [7]
function r() { l[1] = l[1]; s() }
function s() { console.log(l.length) }
r()
function t(i) { l[i] = l[i]; s() }
t(0); t(1); t(4)
