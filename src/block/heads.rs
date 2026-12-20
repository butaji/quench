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
            /// The head whose text is `s`, if one is (for front ends that match text, at build time).
            pub fn named(s: &str) -> Option<Head> {
                HEAD_TEXT.iter().position(|&t| t == s).map(|i| HEADS[i])
            }
            /// The head symbol `r` is, if it is one.
            #[inline]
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
    // Lua statements and structure (see `src/lua/mod.rs` and qc/lua-grammar.qc).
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
    // The forms and operators the compiler names (`qc/compile`).
    Letrec = "letrec*", ReturnStar = "return*", CallStar = "call*", SetValues = "set-values!",
    Nargs = "nargs", GetVa = "get-va", VaFrom = "va-from", At = "at", Emit = "emit", Send = "send",
    ListStar = "list*",
    // The primitives the uniqueness pass names (`qc/expand/unique.rs`).
    Assoc = "assoc", Conj = "conj", Copy = "copy", Next = "next",
}

/// The special forms: a list with one of these heads (unshadowed) is not a call.
pub const SPECIALS: &[Head] = &[
    Head::Define, Head::Fn, Head::Let, Head::Letrec, Head::If, Head::Cond, Head::And, Head::Or, Head::Do, Head::Set, Head::While, Head::For,
    Head::ForIn, Head::Break, Head::Return, Head::ReturnStar, Head::CallStar, Head::LetValues, Head::SetValues, Head::Label, Head::Goto, Head::Quote,
    Head::Nargs, Head::GetVa, Head::VaFrom,
];
