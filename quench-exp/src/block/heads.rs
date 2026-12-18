//! The heads the front ends name: the store interns them first, in this order, so a `Head` is its
//! own symbol id and a front end builds a node without hashing its head.

macro_rules! heads {
    ($($id:ident = $s:literal),* $(,)?) => {
        /// A predeclared head: the symbol of its text.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u32)]
        pub enum Head { $($id),* }
        /// The text of each `Head`, in declaration order.
        pub const HEAD_TEXT: &[&str] = &[$($s),*];
        impl Head {
            pub const fn text(self) -> &'static str {
                HEAD_TEXT[self as usize]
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
    Quote = "quote",
}
