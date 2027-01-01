#!/usr/bin/env python3
"""benches/older.py FILE.lua: the same program for LuaJIT, which has Lua 5.1's operators: a & b is band(a, b) there, and a // b is floor(a / b). What needs 64 bits prints something else
there, so whoever compares checks what both print."""
import re
import sys

TOKEN = re.compile(r"""--\[(=*)\[.*?\]\1\]|--[^\n]*|\s+|\[(=*)\[.*?\]\2\]|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|0[xX][\da-fA-F.]+(?:[pP][+-]?\d+)?|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?|[A-Za-z_]\w*|\.\.\.|\.\.|[=~<>]=|//|::|<<|>>|.""", re.S)
BINARY = {"or": (1, 1), "and": (2, 2), "<": (3, 3), ">": (3, 3), "<=": (3, 3), ">=": (3, 3), "~=": (3, 3), "==": (3, 3), "|": (4, 4), "~": (5, 5), "&": (6, 6), "<<": (7, 7), ">>": (7, 7),
          "..": (9, 8), "+": (10, 10), "-": (10, 10), "*": (11, 11), "/": (11, 11), "//": (11, 11), "%": (11, 11), "^": (14, 13)}
UNARY = 12
NAMES = {"|": "bor", "~": "bxor", "&": "band", "<<": "lshift", ">>": "rshift"}
KEYWORDS = set("and break do else elseif end for function goto if in local or repeat return then until while".split())
HEAD = "local setfenv,band,bor,bxor,lshift,rshift,bnot,floor=setfenv,bit.band,bit.bor,bit.bxor,bit.lshift,bit.rshift,bit.bnot,math.floor math.maxinteger=0x7fffffffffffffffLL "
MISSING = {"coroutine.close": "coroutine.close=function() return true end ", "string.pack": "string.pack=function(_,v) return string.char(v%256,floor(v/256)%256) end ",
           "string.unpack": "string.unpack=function(_,s) local a,b=s:byte(1,2) return a+b*256,3 end ",
           "utf8.": "utf8={char=function(c) if c<128 then return string.char(c) end if c<2048 then return string.char(192+floor(c/64),128+c%64) end return string.char(224+floor(c/4096),128+floor(c/64)%64,128+c%64) end,codepoint=function(s) local a,b=s:byte(1,2) return a<128 and a or (a-192)*64+b-128 end} "}


class Older:
    def __init__(self, text):
        self.tokens = [m[0] for m in TOKEN.finditer(text)]
        self.at = 0

    def blank(self):
        start = self.at
        while self.at < len(self.tokens) and (self.tokens[self.at].isspace() or self.tokens[self.at].startswith("--")):
            self.at += 1
        return "".join(self.tokens[start:self.at])

    def peek(self):
        k = self.at
        while k < len(self.tokens) and (self.tokens[k].isspace() or self.tokens[k].startswith("--")):
            k += 1
        return self.tokens[k] if k < len(self.tokens) else None

    def take(self):
        space = self.blank()
        self.at += 1
        return space + self.tokens[self.at - 1]

    def until(self, close):
        out = []
        while self.peek() != close:
            out.append(self.take() if self.peek() in (",", ";", "=") else self.value(0))
        return "".join(out) + self.take()

    def function(self):
        out = self.take()
        while self.peek() != "(":
            out += self.take()
        while self.peek() != ")":
            out += self.take()
        return out + self.take() + self.block() + self.take()

    def simple(self):
        token = self.peek()
        if token in ("-", "not", "#", "~"):
            sign = self.take()
            inner = self.value(UNARY)
            return f" bnot({inner})" if token == "~" else sign + inner
        if token == "function":
            return self.function()
        out = self.take()
        if token in ("(", "{"):
            out += self.until(")" if token == "(" else "}")
        while True:
            token = self.peek()
            if token in (".", ":"):
                out += self.take() + self.take()
            elif token in ("(", "[", "{"):
                out += self.take() + self.until({"(": ")", "[": "]", "{": "}"}[token])
            elif token and token[0] in "\"'" or token and re.match(r"\[=*\[", token):
                out += self.take()
            else:
                return out

    def value(self, limit):
        out = self.simple()
        while (sign := self.peek()) in BINARY and BINARY[sign][0] > limit:
            word = self.take()
            right = self.value(BINARY[sign][1])
            out = f" {NAMES[sign]}({out},{right})" if sign in NAMES else f" floor({out}/({right}))" if sign == "//" else out + word + right
        return out

    def block(self):
        out, open_blocks, closed = [], 0, []
        while (token := self.peek()) is not None:
            if token in ("end", "until") and not open_blocks:
                break
            if token == "function":
                out.append(self.function())
            elif token == "local":
                out.append(self.take())
                while self.peek() != "function" and self.peek() is not None:
                    out.append(self.take())
                    name = out[-1].strip()
                    if name == "_ENV":
                        self.take()
                        out[-2:] = [f" setfenv(1,{self.value(0)})"]
                        break
                    if self.peek() == "<":
                        self.take()
                        if self.take() == "close":
                            closed.append((open_blocks, name))
                        self.take()
                    if self.peek() != ",":
                        break
                    out.append(self.take())
            elif token == "goto":
                out.append(self.take() + self.take())
            elif token == "::":
                out.append(self.take() + self.take() + self.take())
            elif token in KEYWORDS or token in (",", ";", "="):
                while closed and token == "end" and closed[-1][0] == open_blocks:
                    name = closed.pop()[1]
                    out.append(f" getmetatable({name}).__close({name})")
                open_blocks += token in ("do", "if", "repeat")
                open_blocks -= token in ("end", "until")
                out.append(self.take())
            else:
                value = self.value(0)
                out.append(f" tonumber({value})" if "math.maxinteger" in value else value)
        return "".join(out)


def older(text):
    made = Older(text)
    return HEAD + "".join(way for name, way in MISSING.items() if name in text) + made.block() + made.blank()


if __name__ == "__main__":
    print(older(open(sys.argv[1]).read()), end="")
