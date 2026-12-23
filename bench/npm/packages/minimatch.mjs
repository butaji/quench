import {minimatch} from "minimatch";
const files = []; for (let i = 0; i < 40; i++) files.push(`src/${"abc"[i % 3]}/dir${i % 5}/file${i}.${["js", "ts", "css"][i % 3]}`);
export default () => {
    let n = 0;
    for (const g of ["src/**/*.{js,ts}", "src/a/*/file[0-9].js", "**/dir{1..3}/*", "!src/b/**"]) for (const f of files) if (minimatch(f, g)) n++;
    return n;
};
