//! The heads the front ends name: the store interns them first, in this order, so a `Head` is its
//! own symbol id and a front end builds a node without hashing its head.

use super::{Kind, Ref};

macro_rules! heads {
    ($($id:ident = $s:literal),* $(,)?) => {
        /// A predeclared head: the symbol of its text.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u32)]
        pub enum Head { $($id),* }
        /// The text of each `Head`, in declaration order.
        pub const HEAD_TEXT: &[&str] = &[$($s),*];
        /// Every `Head`, in declaration order: indexed by symbol id.
        const HEADS: &[Head] = &[$(Head::$id),*];
        impl Head {
            pub const fn text(self) -> &'static str {
                HEAD_TEXT[self as usize]
            }
            /// The head symbol `r` is, if it is one.
            pub fn of(r: Ref) -> Option<Head> {
                if r.kind() != Kind::Sym {
                    return None;
                }
                HEADS.get(r.payload() as usize).copied()
            }
        }
    };
}

heads! {
    // Lua statements and structure (see `lua::parse`).
    Chunk = "chunk", Block = "block", Local = "local", Attrib = "attrib", Assign = "assign",
    CallStat = "callstat", If = "if", While = "while", Repeat = "repeat", ForNum = "fornum",
    ForIn = "forin", Function = "function", LocalFunc = "localfunc", Return = "return",
    Break = "break", Goto = "goto", Label = "label", Do = "do", Names = "names", List = "list",
    Field = "field",
    // Lua expressions.
    Nil = "nil", True = "true", False = "false", Vararg = "vararg", Int = "int", Float = "float",
    Str = "str", Func = "func", Name = "name", Index = "index", Call = "call", Method = "method",
    Table = "table", Paren = "paren", And = "and", Or = "or", Neg = "neg", Not = "not", Len = "len",
    BNot = "bnot", Add = "+", Sub = "-", Mul = "*", Div = "/", IDiv = "//", Mod = "%", Pow = "^",
    Concat = "..", Eq = "==", Ne = "~=", Lt = "<", Le = "<=", Gt = ">", Ge = ">=", BAnd = "&",
    BOr = "|", BXor = "~", Shl = "<<", Shr = ">>",
    // QuenchCode.
    Quote = "quote", Quasiquote = "quasiquote", Unquote = "unquote", UnquoteSplicing = "unquote-splicing",
    Define = "define", Fn = "fn", Let = "let", LetValues = "let-values", For = "for", Cond = "cond",
    Else = "else", Get = "get", Put = "put!", Set = "set!", Kind = "kind", Same = "=",
    Wildcard = "_", Ellipsis = "...",
}

/// The special forms' names: a list with one of these heads (unshadowed) is not a call.
pub const SPECIALS: &[&str] = &[
    "define", "fn", "let", "letrec*", "if", "cond", "and", "or", "do", "set!", "while", "for", "forin", "break", "return", "return*", "call*", "let-values",
    "set-values!", "label", "goto", "quote", "nargs", "get-va", "va-from",
];
