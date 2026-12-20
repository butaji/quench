// Shared pinned shell inventory. Only the driver registration runs here.
import {execFileSync} from "node:child_process";
import {runInNewContext} from "node:vm";
import {inflateSync} from "node:zlib";

const revision = "06785cf861ac44855f168cbbe829278c2802e6de";
const root = process.argv[2];
if (!root) throw Error("Expected a JetStream 3.0 repository path");

// Read every file directly from the pinned tree, including the suite registration code.
export function source(path) {
    const blob = execFileSync("git", ["-C", root, "show", revision + ":" + path.replace(/^\.\//, "")],
        {maxBuffer: 256 * 1024 * 1024});
    return path.endsWith(".z") ? inflateSync(blob) : blob;
}

const driver = source("JetStreamDriver.js");
const settings = {
    isInBrowser: false,
    JetStreamParams: {testList: [], prefetchResources: false, testIterationCountMap: {}, testWorstCaseCountMap: {}},
};
export const registration = `"use strict";
Object.assign(globalThis, ${JSON.stringify(settings)});
${driver}
`;
const context = {};
runInNewContext(registration, context, {filename: "JetStreamDriver.js"});
export const plans = context.JetStream.benchmarks;
if (!plans.length) throw Error("No default shell workloads registered");
export const modes = [[], ["--no-jit"]];
