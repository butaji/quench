#!/usr/bin/env node
<!-- This open HTML comment is valid in a Script.
let value = 3;
const postdecrement = value-->0;
const text = "--> in a string";
const template = `<!-- and --> in a template`;
/* A line terminator inside this comment makes the following close comment valid.
*/ --> Ignore this line.
Function("'use strict'; <!--")();
console.log(postdecrement, value, text, template);
