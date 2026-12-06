//! A generated program as data, and its JavaScript text. Every program terminates: loops are counted, a
//! function calls only functions before it, and strings a local holds are clamped (`clamp`), so no tier can
//! disagree by running out of time or memory, only by computing a different answer.

/// The operands a function body reads: its two parameters, its locals and the counters of its open loops.
#[derive(Clone, Copy)]
pub enum Slot {
    Param(u8),
    Local(u8),
    Counter(u8),
}

#[derive(Clone)]
pub enum Expr {
    Lit(&'static str),
    Int(i32),
    Read(Slot),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Unary(&'static str, Box<Expr>),
    Field(Box<Expr>, u8),
    Element(Box<Expr>, Box<Expr>),
    /// A call of an earlier function, by index.
    Call(u8, Box<Expr>, Box<Expr>),
    /// An object of shape `Shape`, with the operand as its first field.
    Make(Shape, Box<Expr>),
    Array(Vec<Expr>),
    Choose(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// The object shapes a program builds: two classes that store their fields in different orders, and a literal.
#[derive(Clone, Copy)]
pub enum Shape {
    First,
    Second,
    Literal,
}

#[derive(Clone)]
pub enum Stmt {
    Set(u8, Expr),
    SetField(Expr, u8, Expr),
    SetElement(Expr, Expr, Expr),
    Delete(Expr, u8),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    /// A counted loop: its trip count and body; its counter is `Slot::Counter(depth)`.
    Loop(u16, Vec<Stmt>),
    Try(Vec<Stmt>),
    Throw(Expr),
    Return(Expr),
}

#[derive(Clone)]
pub struct Function {
    pub body: Vec<Stmt>,
    pub result: Expr,
}

/// A hot call of one function: its arguments before and after iteration `switch`, where speculation on the
/// first ones must leave compiled code.
#[derive(Clone)]
pub struct Driver {
    pub function: u8,
    pub early: [&'static str; 2],
    pub late: [&'static str; 2],
    pub calls: u16,
    pub switch: u16,
}

#[derive(Clone)]
pub struct Program {
    pub functions: Vec<Function>,
    pub drivers: Vec<Driver>,
}

/// The parameters each function takes, the locals it declares, and the fields each shape has.
pub const PARAMS: u8 = 2;
pub const LOCALS: u8 = 4;
pub const FIELDS: u8 = 3;

/// The calls either side of a driver's switch that print, so the change of arguments shows in the output.
const SWITCH_WINDOW: u16 = 2;
/// A driver prints every this many calls, so a long run shows its progress.
const PRINT_EVERY: u16 = 250;

/// The prelude every program shares: how a result prints, the string clamp, and the shapes. Sloppy mode, so a
/// store to a primitive is ignored rather than thrown and most runs reach the code after it.
const PRELUDE: &str = r#"const LONGEST = 64;
function clamp(v) { return typeof v === "string" && v.length > LONGEST ? v.slice(0, LONGEST) : v; }
function show(v) {
  if (typeof v === "number" && Object.is(v, -0)) return "-0";
  if (typeof v === "function") return "F";
  if (Array.isArray(v)) return "A" + v.length + ":" + v.slice(0, 5).map(show).join(",");
  if (typeof v === "object" && v !== null) return "O" + Object.keys(v).join(",");
  return typeof v + ":" + String(v);
}
function mix(h, s) { for (let k = 0; k < s.length; k++) h = (h * 31 + s.charCodeAt(k)) | 0; return h; }
class C0 { constructor(v) { this.f0 = v; this.f1 = 1; this.f2 = "c"; } }
class C1 { constructor(v) { this.f2 = 2.5; this.f1 = v; this.f0 = null; } }
"#;

impl Program {
    pub fn render(&self) -> String {
        let mut text = String::from(PRELUDE);
        for (index, function) in self.functions.iter().enumerate() {
            function.render(index, &mut text);
        }
        text.push_str("let h = 0;\n");
        for driver in &self.drivers {
            driver.render(&mut text);
        }
        text.push_str("console.log(\"hash\", h);\n");
        text
    }
}

impl Function {
    fn render(&self, index: usize, text: &mut String) {
        text.push_str(&format!(
            "function g{index}(a0, a1) {{\n  let x0 = a0, x1 = a1, x2 = new C0(a0), x3 = [a1];\n"
        ));
        render_block(&self.body, 1, 0, text);
        text.push_str(&format!(
            "  return [{}, x0, x1, x2, x3];\n}}\n",
            self.result.render()
        ));
    }
}

impl Driver {
    fn render(&self, text: &mut String) {
        let argument = |side: usize| {
            format!(
                "i < {} ? {} : {}",
                self.switch, self.early[side], self.late[side]
            )
        };
        let last = self.calls - 1;
        let edge = self.switch.saturating_sub(SWITCH_WINDOW);
        text.push_str(&format!(
            "for (let i = 0; i < {calls}; i++) {{\n  let r;\n  try {{ r = show(g{f}({a}, {b})); }} catch (e) {{ r = \"E\" + (e && e.name); }}\n  h = mix(h, r);\n  if (i % {every} === 0 || (i >= {edge} && i <= {top}) || i === {last}) console.log(\"g{f}\", i, r);\n}}\n",
            calls = self.calls, f = self.function, a = argument(0), b = argument(1), every = PRINT_EVERY,
            top = self.switch + SWITCH_WINDOW,
        ));
    }
}

fn render_block(body: &[Stmt], indent: usize, depth: u8, text: &mut String) {
    for stmt in body {
        stmt.render(indent + 1, depth, text);
    }
}

impl Stmt {
    fn render(&self, indent: usize, depth: u8, text: &mut String) {
        let pad = "  ".repeat(indent);
        let line = match self {
            Stmt::Set(local, value) => format!("x{local} = clamp({});", value.render()),
            Stmt::SetField(object, field, value) => {
                format!("({}).f{field} = {};", object.render(), value.render())
            }
            Stmt::SetElement(object, key, value) => {
                format!(
                    "({})[{}] = {};",
                    object.render(),
                    key.render(),
                    value.render()
                )
            }
            Stmt::Delete(object, field) => format!("delete ({}).f{field};", object.render()),
            Stmt::Throw(value) => format!("throw {};", value.render()),
            Stmt::Return(value) => format!("return {};", value.render()),
            compound => return compound.render_compound(&pad, indent, depth, text),
        };
        text.push_str(&format!("{pad}{line}\n"));
    }

    fn render_compound(&self, pad: &str, indent: usize, depth: u8, text: &mut String) {
        match self {
            Stmt::If(test, then, otherwise) => {
                text.push_str(&format!("{pad}if ({}) {{\n", test.render()));
                render_block(then, indent, depth, text);
                text.push_str(&format!("{pad}}} else {{\n"));
                render_block(otherwise, indent, depth, text);
            }
            Stmt::Loop(trip, body) => {
                text.push_str(&format!(
                    "{pad}for (let i{depth} = 0; i{depth} < {trip}; i{depth}++) {{\n"
                ));
                render_block(body, indent, depth + 1, text);
            }
            Stmt::Try(body) => {
                text.push_str(&format!("{pad}try {{\n"));
                render_block(body, indent, depth, text);
                text.push_str(&format!(
                    "{pad}}} catch (e) {{ x3 = \"E\" + (e && e.name); }}\n"
                ));
                return;
            }
            _ => unreachable!("simple statements render in `render`"),
        }
        text.push_str(&format!("{pad}}}\n"));
    }
}

impl Expr {
    pub fn render(&self) -> String {
        match self {
            Expr::Lit(text) => (*text).to_owned(),
            Expr::Int(value) => format!("({value})"),
            Expr::Read(slot) => slot.render(),
            operation => operation.render_operation(),
        }
    }

    fn render_operation(&self) -> String {
        match self {
            Expr::Binary(op, left, right) => format!("({} {op} {})", left.render(), right.render()),
            Expr::Unary(op, operand) => format!("({op}({}))", operand.render()),
            Expr::Field(object, field) => format!("({}).f{field}", object.render()),
            Expr::Element(object, key) => format!("({})[{}]", object.render(), key.render()),
            Expr::Call(callee, a, b) => format!("g{callee}({}, {})", a.render(), b.render()),
            Expr::Make(shape, value) => shape.render(&value.render()),
            Expr::Array(items) => format!(
                "[{}]",
                items
                    .iter()
                    .map(Expr::render)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Expr::Choose(test, yes, no) => {
                format!("({} ? {} : {})", test.render(), yes.render(), no.render())
            }
            _ => unreachable!("atoms render in `render`"),
        }
    }
}

impl Slot {
    fn render(self) -> String {
        match self {
            Slot::Param(index) => format!("a{index}"),
            Slot::Local(index) => format!("x{index}"),
            Slot::Counter(depth) => format!("i{depth}"),
        }
    }
}

impl Shape {
    fn render(self, value: &str) -> String {
        match self {
            Shape::First => format!("new C0({value})"),
            Shape::Second => format!("new C1({value})"),
            Shape::Literal => format!("({{ f0: {value}, f1: 3 }})"),
        }
    }
}
