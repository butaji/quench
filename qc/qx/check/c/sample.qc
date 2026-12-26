(4 program (count count loop) ("local a, b, c, x = " 0 ", " 1 ", 1, 0.5\n" 2 "\nprint(a)\n")
  ("let a = " 0 ", b = " 1 ", c = 1, x = 0.5;\n" 2 "\nconsole.log(a);\n")
  ("int main(void) {\nNUM a = " 0 ", b = " 1 ", c = 1; double x = 0.5;\n" 2 "\nshow(a); return 0; }\n"))
(2 program (count count loop) ("local a, b, c, x = " 0 ", " 1 ", 1, 0.5\n" 2 "\nprint(string.format('%.17g', x))\n")
  ("let a = " 0 ", b = " 1 ", c = 1, x = 0.5;\n" 2 "\nconsole.log(x);\n")
  ("int main(void) {\nNUM a = " 0 ", b = " 1 ", c = 1; double x = 0.5;\n" 2 "\nshow_real(x); return 0; }\n"))
(5 program (block num count count)
  ("local function f(a, b)\nlocal c, x = 1, 0.5\n" 0 "return " 1 "\nend\nprint(f(" 2 ", " 3 "))\n")
  ("function f(a, b) {\nlet c = 1, x = 0.5;\n" 0 "return " 1 ";\n}\nconsole.log(f(" 2 ", " 3 "));\n")
  ("NUM f(NUM a, NUM b) {\nNUM c = 1; double x = 0.5;\n" 0 "return " 1 ";\n}\nint main(void) { show(CALL(f(" 2 ", " 3
    "))); return 0; }\n"))
(5 program (block num block num count count count)
  ("local function f(a, b)\nlocal c, x = 1, 0.5\n" 0 "return " 1
    "\nend\nlocal function g(a, b)\nlocal c, x = 2, 1.5\nfor i = 1, " 6 " do\na = a + f(i, b)\n" 2 "end\nreturn " 3
    "\nend\nprint(g(" 4 ", " 5 "))\n")
  ("function f(a, b) {\nlet c = 1, x = 0.5;\n" 0 "return " 1
    ";\n}\nfunction g(a, b) {\nlet c = 2, x = 1.5;\nfor (let i = 1; i <= " 6 "; i++) {\na = a + f(i, b);\n" 2
    "}\nreturn " 3 ";\n}\nconsole.log(g(" 4 ", " 5 "));\n")
  ("NUM f(NUM a, NUM b) {\nNUM c = 1; double x = 0.5;\n" 0 "return " 1
    ";\n}\nNUM g(NUM a, NUM b) {\nNUM c = 2; double x = 1.5;\nFOR (i, 1, " 6 ") {\na = ADD(a, CALL(f(i, b)));\n" 2
    "}\nreturn " 3 ";\n}\nint main(void) { show(CALL(g(" 4 ", " 5 "))); return 0; }\n"))
(4 program (num num num count)
  ("local function f(a, b, c)\nlocal x = 0.5\nif a < 2 then return " 0 " end\nreturn f(a - 1, " 1 ", b) + f(a - 2, c, "
    2 ")\nend\nprint(f(12, " 3 ", 1))\n")
  ("function f(a, b, c) {\nlet x = 0.5;\nif (a < 2) return " 0 ";\nreturn f(a - 1, " 1 ", b) + f(a - 2, c, " 2
    ");\n}\nconsole.log(f(12, " 3 ", 1));\n")
  ("NUM f(NUM a, NUM b, NUM c) {\ndouble x = 0.5;\nIF (LT(a, 2)) return " 0 ";\nreturn ADD(CALL(f(SUB(a, 1), " 1
    ", b)), CALL(f(SUB(a, 2), c, " 2 ")));\n}\nint main(void) { show(CALL(f(12, " 3 ", 1))); return 0; }\n"))
(3 program (num num num test count)
  ("local function f(a, b, c)\nlocal x = 0.5\nif a < 1 then return " 0 " end\nif " 3 " then return f(a - 1, " 1
    ", c) end\nreturn f(a - 1, b, " 2 ")\nend\nprint(f(900, " 4 ", 1))\n")
  ("function f(a, b, c) {\nlet x = 0.5;\nif (a < 1) return " 0 ";\nif (" 3 ") return f(a - 1, " 1
    ", c);\nreturn f(a - 1, b, " 2 ");\n}\nconsole.log(f(900, " 4 ", 1));\n")
  ("NUM f(NUM a, NUM b, NUM c) {\ndouble x = 0.5;\nIF (LT(a, 1)) return " 0 ";\nIF (" 3 ") return CALL(f(SUB(a, 1), " 1
    ", c));\nreturn CALL(f(SUB(a, 1), b, " 2 "));\n}\nint main(void) { show(CALL(f(900, " 4 ", 1))); return 0; }\n"))
(4 program (block num test count count)
  ("local total, seen = 0, false\nlocal function add(a, b)\nlocal c, x = 1, 0.5\n" 0 "total = total + " 1 "\nif " 2
    " then seen = not seen end\nend\nfor i = 1, " 3 " do\nadd(i, " 4 ")\nend\nprint(\"total\", total, seen)\n")
  ("let total = 0, seen = false;\nfunction add(a, b) {\nlet c = 1, x = 0.5;\n" 0 "total = total + " 1 ";\nif (" 2
    ") seen = !seen;\n}\nfor (let i = 1; i <= " 3 "; i++) {\nadd(i, " 4 ");\n}\nconsole.log(\"total\", total, seen);\n")
  ("static NUM total; static int seen;\nvoid add(NUM a, NUM b) {\nNUM c = 1; double x = 0.5;\n" 0 "total = ADD(total, "
    1 ");\nIF (" 2 ") seen = !TRUE(seen);\n}\nint main(void) {\nFOR (i, 1, " 3 ") {\nCALL(add(i, " 4
    "));\n}\nsay(\"total \", total, seen ? \" true\\n\" : \" false\\n\"); told(); return 0; }\n"))
(4 program (block test test count count)
  ("local function holds(a, b)\nlocal c, x = 1, 0.5\n" 0 "if " 1 " then return true end\nreturn " 2
    "\nend\nlocal n = 0\nfor i = 1, " 3 " do\nif holds(i, " 4 ") then n = n + 1 end\nend\nprint(n)\n")
  ("function holds(a, b) {\nlet c = 1, x = 0.5;\n" 0 "if (" 1 ") return true;\nreturn " 2
    ";\n}\nlet n = 0;\nfor (let i = 1; i <= " 3 "; i++) {\nif (holds(i, " 4 ")) n = n + 1;\n}\nconsole.log(n);\n")
  ("int holds(NUM a, NUM b) {\nNUM c = 1; double x = 0.5;\n" 0 "IF (" 1 ") return 1;\nreturn FLAG(" 2
    ");\n}\nint main(void) {\nNUM n = 0;\nFOR (i, 1, " 3 ") {\nIF (TRUE(CALL(holds(i, " 4
    ")))) n = ADD(n, 1);\n}\nshow(n); return 0; }\n"))
(4 program (count count test flag block test flag)
  ("local a, b, c, x = " 0 ", " 1 ", 1, 0.5\nlocal p, q = " 2 ", false\nfor i = 1, " 0 " do\nif " 3 " then\n" 4 "q = " 5
    "\nelse\np = " 6 "\nend\na = a + i\nend\nprint(a, p, q)\n")
  ("let a = " 0 ", b = " 1 ", c = 1, x = 0.5;\nlet p = " 2 ", q = false;\nfor (let i = 1; i <= " 0 "; i++) {\nif (" 3
    ") {\n" 4 "q = " 5 ";\n} else {\np = " 6 ";\n}\na = a + i;\n}\nconsole.log(a, p, q);\n")
  ("int main(void) {\nNUM a = " 0 ", b = " 1 ", c = 1; double x = 0.5;\nint p = FLAG(" 2 "), q = 0;\nFOR (i, 1, " 0
    ") {\nIF (" 3 ") {\n" 4 "q = FLAG(" 5 ");\n} else {\np = FLAG(" 6
    ");\n}\na = ADD(a, i);\n}\nsay(\"\", a, p ? \" true\" : \" false\"); puts(q ? \" true\" : \" false\"); told(); \
     return 0; }\n"))
(4 program (count block test test)
  ("local a, b, c, x = 3, " 0 ", 1, 0.5\nfor i = 1, 10 do\n" 1 "if " 2
    " then\nprint(\"row \" .. i .. \" a \" .. a)\nelseif " 3
    " then\nprint(\"b\", b)\nelse\nio.write(\"c= \", c, \" % \\n\")\nend\nend\n")
  ("let a = 3, b = " 0 ", c = 1, x = 0.5;\nfor (let i = 1; i <= 10; i++) {\n" 1 "if (" 2
    ") {\nconsole.log(\"row \" + i + \" a \" + a);\n} else if (" 3
    ") {\nconsole.log(\"b\", b);\n} else {\nconsole.log(`c= ${c} % `);\n}\n}\n")
  ("int main(void) {\nNUM a = 3, b = " 0 ", c = 1; double x = 0.5;\nFOR (i, 1, 10) {\n" 1 "IF (" 2
    ") {\nsay(\"row \", i, \"\"); say(\" a \", a, \"\\n\");\n} else IF (" 3
    ") {\nsay(\"b \", b, \"\\n\");\n} else {\nsay(\"c= \", c, \" % \\n\");\n}\n}\ntold(); return 0; }\n"))
(4 program (num test num num count)
  ("function ping(a, b, c)\nlocal x = 0.5\nif a < 1 then return " 0 " end\nreturn pong(a - 1, " 2
    ", c)\nend\nfunction pong(a, b, c)\nlocal x = 1.5\nif a < 1 or " 1 " then return b end\nreturn ping(a - 1, b, " 3
    ")\nend\nprint(ping(300, " 4 ", 1))\n")
  ("function ping(a, b, c) {\nlet x = 0.5;\nif (a < 1) return " 0 ";\nreturn pong(a - 1, " 2
    ", c);\n}\nfunction pong(a, b, c) {\nlet x = 1.5;\nif (a < 1 || " 1 ") return b;\nreturn ping(a - 1, b, " 3
    ");\n}\nconsole.log(ping(300, " 4 ", 1));\n")
  ("NUM pong(NUM a, NUM b, NUM c);\nNUM ping(NUM a, NUM b, NUM c) {\ndouble x = 0.5;\nIF (LT(a, 1)) return " 0
    ";\nreturn CALL(pong(SUB(a, 1), " 2 ", c));\n}\nNUM pong(NUM a, NUM b, NUM c) {\ndouble x = 1.5;\nIF (OR(LT(a, 1), "
    1 ")) return b;\nreturn CALL(ping(SUB(a, 1), b, " 3 "));\n}\nint main(void) { show(CALL(ping(300, " 4
    ", 1))); return 0; }\n"))
(3 program (block text count count)
  ("local function mix(x, a)\nlocal b, c = 2, 1\n" 0 "return " 1 "\nend\nlocal s = 0.5\nfor i = 1, " 2
    " do\ns = mix(s, i) * 0.5 + 0.25\nend\nprint(string.format(\"%.17g %d\", s, " 3 "))\n")
  ("function mix(x, a) {\nlet b = 2, c = 1;\n" 0 "return " 1 ";\n}\nlet s = 0.5;\nfor (let i = 1; i <= " 2
    "; i++) {\ns = mix(s, i) * 0.5 + 0.25;\n}\nconsole.log(s, " 3 ");\n")
  ("double mix(double x, NUM a) {\nNUM b = 2, c = 1;\n" 0 "return " 1
    ";\n}\nint main(void) {\ndouble s = 0.5;\nFOR (i, 1, " 2
    ") {\ns = FADD(FMUL(CALL(mix(s, i)), 0.5), 0.25);\n}\nprintf(\"%.17g %d\\n\", s, " 3 "); told(); return 0; }\n"))
(12 stmt (num-name num) (0 " = " 1) (0 " = " 1 ";") (0 " = " 1 ";"))
(2 stmt (num-name num-name) (0 " = " 1) (0 " = " 1 ";") (0 " = " 1 ";"))
(4 stmt (text-name text) (0 " = " 1) (0 " = " 1 ";") (0 " = " 1 ";"))
(5 stmt (test block) ("if " 0 " then\n" 1 "end") ("if (" 0 ") {\n" 1 "}") ("IF (" 0 ") {\n" 1 "}"))
(5 stmt (test block block) ("if " 0 " then\n" 1 "else\n" 2 "end") ("if (" 0 ") {\n" 1 "} else {\n" 2 "}")
  ("IF (" 0 ") {\n" 1 "} else {\n" 2 "}"))
(4 stmt (loop) (0) (0) (0))
(5 loop (fresh count num-name num-name block) ("for " 0 " = 1, " 1 " do\n" 2 " = " 3 " + " 0 "\n" 4 "end")
  ("for (let " 0 " = 1; " 0 " <= " 1 "; " 0 "++) {\n" 2 " = " 3 " + " 0 ";\n" 4 "}")
  ("FOR (" 0 ", 1, " 1 ") {\n" 2 " = ADD(" 3 ", " 0 ");\n" 4 "}"))
(3 loop (fresh count num-name num block) ("for " 0 " = " 1 ", 1, -1 do\n" 2 " = " 3 " ~ " 0 "\n" 4 "end")
  ("for (let " 0 " = " 1 "; " 0 " >= 1; " 0 "--) {\n" 2 " = " 3 " ^ " 0 ";\n" 4 "}")
  ("DOWN (" 0 ", " 1 ", 1) {\n" 2 " = XOR(" 3 ", " 0 ");\n" 4 "}"))
(3 loop (fresh count test block) ("local " 0 " = 0\nwhile " 0 " < " 1 " and " 2 " do\n" 0 " = " 0 " + 1\n" 3 "end")
  ("let " 0 " = 0;\nwhile (" 0 " < " 1 " && " 2 ") {\n" 0 " = " 0 " + 1;\n" 3 "}")
  ("NUM " 0 " = 0; ENTER;\nWHILE (AND(LT(" 0 ", " 1 "), " 2 ")) {\n" 0 " = ADD(" 0 ", 1);\n" 3 "}"))
(2 loop (fresh count test block) ("local " 0 " = 0\nrepeat\n" 0 " = " 0 " + 1\n" 3 "until " 0 " >= " 1 " or " 2)
  ("let " 0 " = 0;\ndo {\n" 0 " = " 0 " + 1;\n" 3 "} while (!(" 0 " >= " 1 " || " 2 "));")
  ("NUM " 0 " = 0; ENTER;\ndo {\n" 0 " = ADD(" 0 ", 1);\n" 3 "} WHILE (!OR(GE(" 0 ", " 1 "), " 2 "));"))
(2 loop (fresh count test num-name num) ("for " 0 " = 1, " 1 " do\nif " 2 " then break end\n" 3 " = " 4 " + " 0 "\nend")
  ("for (let " 0 " = 1; " 0 " <= " 1 "; " 0 "++) {\nif (" 2 ") break;\n" 3 " = " 4 " + " 0 ";\n}")
  ("FOR (" 0 ", 1, " 1 ") {\nIF (" 2 ") break;\n" 3 " = ADD(" 4 ", " 0 ");\n}"))
(3 num-name () ("a") ("a") ("a"))
(3 num-name () ("b") ("b") ("b"))
(2 num-name () ("c") ("c") ("c"))
(1 text-name () ("x") ("x") ("x"))
(2 count () ("10") ("10") ("10"))
(2 count () ("37") ("37") ("37"))
(1 count () ("4") ("4") ("4"))
(1 count () ("64") ("64") ("64"))
(5 num (num-name) (0) (0) (0))
(2 num () ("1") ("1") ("1"))
(1 num () ("7") ("7") ("7"))
(1 num () ("-3") ("-3") ("-3"))
(5 num (num num) ("(" 0 " + " 1 ")") ("(" 0 " + " 1 ")") ("ADD(" 0 ", " 1 ")"))
(4 num (num num) ("(" 0 " - " 1 ")") ("(" 0 " - " 1 ")") ("SUB(" 0 ", " 1 ")"))
(3 num (num) ("(" 0 " * 3)") ("(" 0 " * 3)") ("MUL(" 0 ", 3)"))
(2 num (num-name num-name) ("(" 0 " * " 1 " % 1009)") ("(" 0 " * " 1 " % 1009)") ("MOD(MUL(" 0 ", " 1 "), 1009)"))
(4 num (num) ("(" 0 " % 17)") ("(" 0 " % 17)") ("MOD(" 0 ", 17)"))
(3 num (num) ("(" 0 " // 2)") ("Math.floor(" 0 " / 2)") ("DIV(" 0 ", 2)"))
(2 num (num) ("(" 0 " & 255)") ("(" 0 " & 255)") ("BAND(" 0 ", 255)"))
(1 num (num num) ("(" 0 " ~ " 1 ")") ("(" 0 " ^ " 1 ")") ("XOR(" 0 ", " 1 ")"))
(1 num (num num) ("(" 0 " | " 1 ")") ("(" 0 " | " 1 ")") ("BOR(" 0 ", " 1 ")"))
(1 num (num) ("(" 0 " << 3)") ("(" 0 " << 3)") ("SHL(" 0 ", 3)"))
(1 num (num) ("(" 0 " >> 2)") ("(" 0 " >>> 2)") ("SHR(" 0 ", 2)"))
(1 text (text-name) (0) (0) (0))
(1 text () ("0.25") ("0.25") ("0.25"))
(1 text () ("1.5") ("1.5") ("1.5"))
(2 text (text text) ("(" 0 " + " 1 ")") ("(" 0 " + " 1 ")") ("FADD(" 0 ", " 1 ")"))
(2 text (text text) ("(" 0 " - " 1 ")") ("(" 0 " - " 1 ")") ("FSUB(" 0 ", " 1 ")"))
(2 text (text text) ("(" 0 " * " 1 ")") ("(" 0 " * " 1 ")") ("FMUL(" 0 ", " 1 ")"))
(1 text (text) ("(" 0 " / 3.0)") ("(" 0 " / 3)") ("FDIV(" 0 ", 3.0)"))
(4 test (num num) (0 " < " 1) (0 " < " 1) ("LT(" 0 ", " 1 ")"))
(2 test (num num) (0 " >= " 1) (0 " >= " 1) ("GE(" 0 ", " 1 ")"))
(3 test (num) ("(" 0 ") % 3 == 0") ("(" 0 ") % 3 === 0") ("EQ(MOD(" 0 ", 3), 0)"))
(2 test (num num) (0 " ~= " 1) (0 " !== " 1) ("!EQ(" 0 ", " 1 ")"))
(1 test (text text) (0 " < " 1) (0 " < " 1) ("LT(" 0 ", " 1 ")"))
(1 test (test test) ("(" 0 " and " 1 ")") ("(" 0 " && " 1 ")") ("AND(" 0 ", " 1 ")"))
(1 test (test test) ("(" 0 " or " 1 ")") ("(" 0 " || " 1 ")") ("OR(" 0 ", " 1 ")"))
(3 flag (test) (0) (0) (0))
(1 flag () ("p") ("p") ("TRUE(p)"))
(1 flag () ("not p") ("!p") ("!TRUE(p)"))
(1 flag () ("not q") ("!q") ("!TRUE(q)"))
(1 flag (test) ("(q and " 0 ")") ("(q && " 0 ")") ("AND(TRUE(q), " 0 ")"))
(1 num (num num) ("math.max(" 0 ", " 1 ")") ("Math.max(" 0 ", " 1 ")") ("MOST(" 0 ", " 1 ")"))
(1 num (num num) ("math.min(" 0 ", " 1 ")") ("Math.min(" 0 ", " 1 ")") ("LEAST(" 0 ", " 1 ")"))
(1 num (num) ("math.abs(" 0 ")") ("Math.abs(" 0 ")") ("SIZE(" 0 ")"))
(1 num (num num) ("(" 0 " % (" 1 " % 7 + 1))") ("(" 0 " % (" 1 " % 7 + 1))") ("MODV(" 0 ", ADD(MOD(" 1 ", 7), 1))"))
(1 num (num num) ("(" 0 " // (" 1 " % 5 + 2))") ("Math.floor(" 0 " / (" 1 " % 5 + 2))")
  ("DIVV(" 0 ", ADD(MOD(" 1 ", 5), 2))"))
