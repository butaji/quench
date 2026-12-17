function minimum(current) {
    while (current.left) current = current.left;
    return current.x;
}

const root = {left: undefined, x: 24};
if (process.argv[2]) root.left = {left: undefined, x: 26};
console.log(minimum(root));
