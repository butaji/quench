function make(key) { return {key}; }

function run(present) {
    const child = {value: present ? 26 : 33};
    const key = present ? child : undefined;
    const entry = make(key);
    if (entry.key === child) return child.value;
    return 24;
}
console.log(run(process.argv[2]));
