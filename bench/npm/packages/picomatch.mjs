import picomatch from "picomatch";
const files = []; for (let i = 0; i < 100; i++) files.push(`src/${"abc"[i % 3]}/dir${i % 5}/file${i}.${["js", "ts", "css"][i % 3]}`);
export default () => {
    let n = 0;
    for (const g of ["src/**/*.{js,ts}", "src/a/*/file[0-9].js", "**/dir(1|2)/*", "!src/b/**"]) { const m = picomatch(g); for (const f of files) if (m(f)) n++; }
    return n;
};
