"use strict";
console.log(before, sloppy());
try { undeclared = 1; } catch (error) { console.log(error.name); }
