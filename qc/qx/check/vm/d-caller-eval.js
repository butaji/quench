function name(f){var c=eval("f['caller']");return c&&c.name}
function inner(){return name(inner)}
function outer(){return inner()}
print(outer()==="outer"?"ok":"no caller")
