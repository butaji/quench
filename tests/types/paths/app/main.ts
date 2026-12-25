import { one } from "@/lib/one";
import { one as same } from "exact";
import { kit } from "~lib/kit";
import { again, kit as k2 } from "../lib/all";
import { one as js } from "../lib/one.js";
if (one + same + again + js !== 4 || kit + k2 !== "kitkit") throw new Error("a path found another file");
console.log("holds");
