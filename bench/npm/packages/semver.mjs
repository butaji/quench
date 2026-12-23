import semver from "semver";
const vs = []; for (let i = 0; i < 60; i++) vs.push(`${i % 7}.${(i * 7) % 11}.${(i * 13) % 17}${i % 5 ? "" : "-beta." + i}`);
export default () => {
    let n = 0;
    for (const v of vs) for (const r of ["^1.2.3", ">=2.0.0 <4.0.0 || 5.x", "~3.4"]) if (semver.satisfies(v, r)) n++;
    return n + semver.sort([...vs]).join().length;
};
