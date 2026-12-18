//! Indexed HIR and resolved program metadata for native Lua lowering.

use quench_lua::ast::{BinOp, UnOp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UpvalId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlobalId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StrId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TableSiteId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureKind {
    None = 0,
    Immutable = 1,
    MutableBox = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpvalCapture {
    pub from_parent_upval: bool,
    pub source_index: u32,
    pub is_box: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinFn {
    Print,
    Error,
    Assert,
    Pcall,
    Tonumber,
    Tostring,
    Type,
    Next,
    Pairs,
    Ipairs,
    Setmetatable,
    Getmetatable,
    Select,
    Rawget,
    Rawset,
    Rawequal,
    Rawlen,
    Require,
    MathAbs,
    MathFloor,
    MathCeil,
    MathSqrt,
    MathSin,
    MathCos,
    MathMin,
    MathMax,
    MathFmod,
    MathType,
    BitBand,
    BitBor,
    BitBxor,
    BitBnot,
    BitLshift,
    BitRshift,
    TblNew,
    TblInsert,
    TblRemove,
    TblConcat,
    StrLen,
    StrSub,
    StrByte,
    StrChar,
    StrRep,
    StrFormat,
    IoWrite,
    IoFlush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinLib {
    Math = 0,
    Table = 1,
    String = 2,
    Bit = 3,
    Io = 4,
    IoStdout = 5,
}

#[derive(Clone, Debug)]
pub enum IrLValue {
    Local(LocalId),
    Upval(UpvalId, bool),
    Global(GlobalId),
    Field { table: IrExpr, key: StrId },
    Index { table: IrExpr, key: Box<IrExpr> },
}

#[derive(Clone, Debug)]
pub struct IrCall {
    pub id: u32,
    pub callee: Box<IrExpr>,
    pub method: Option<StrId>,
    pub args: Vec<IrExpr>,
}

#[derive(Clone, Debug)]
pub enum IrTableField {
    Positional(IrExpr),
    Named(StrId, IrExpr),
    Indexed(IrExpr, IrExpr),
}

#[derive(Clone, Debug, Default)]
pub struct IrBlock {
    pub stmts: Vec<IrStmt>,
}

#[derive(Clone, Debug)]
pub enum IrStmt {
    Do(IrBlock),
    Assign { targets: Vec<IrLValue>, values: Vec<IrExpr> },
    Local { locals: Vec<LocalId>, values: Vec<IrExpr> },
    Call(IrCall),
    If { branches: Vec<(IrExpr, IrBlock)>, else_block: Option<IrBlock> },
    While { cond: IrExpr, body: IrBlock },
    Repeat { body: IrBlock, cond: IrExpr },
    ForNum { var: LocalId, start: IrExpr, stop: IrExpr, step: Option<IrExpr>, body: IrBlock },
    ForIn { vars: Vec<LocalId>, iters: Vec<IrExpr>, body: IrBlock },
    Return(Vec<IrExpr>),
    Break,
}

#[derive(Clone, Debug)]
pub enum IrExpr {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(StrId),
    Local(LocalId),
    Upval(UpvalId, bool),
    Global(GlobalId),
    ArgTable,
    BuiltinFn(BuiltinFn),
    BuiltinLib(BuiltinLib),
    Unary { op: UnOp, expr: Box<IrExpr> },
    Binary { op: BinOp, left: Box<IrExpr>, right: Box<IrExpr> },
    Table { site: TableSiteId, fields: Vec<IrTableField> },
    Closure(FuncId),
    Call(IrCall),
    Field { table: Box<IrExpr>, key: StrId },
    Index { table: Box<IrExpr>, key: Box<IrExpr> },
}

impl IrExpr {
    pub fn is_call(&self) -> bool {
        matches!(self, Self::Call(_))
    }
}

pub struct FuncHir {
    pub id: FuncId,
    pub parent: Option<usize>,
    pub params: Vec<LocalId>,
    pub num_locals: usize,
    pub local_captures: Vec<CaptureKind>,
    pub local_reassigned: Vec<u8>,
    pub upvals: Vec<UpvalCapture>,
    pub body: IrBlock,
}

pub struct ProgramHir {
    pub funcs: Vec<FuncHir>,
    pub strings: Vec<Vec<u8>>,
    pub num_globals: usize,
    pub global_names: Vec<String>,
    pub global_mutated: Vec<u8>,
    pub num_table_sites: usize,
    pub num_calls: usize,
}

pub fn assign_call_ids(prog: &mut ProgramHir) {
    let mut next_id = 0_u32;
    for f in &mut prog.funcs {
        assign_call_ids_block(&mut f.body, &mut next_id);
    }
    prog.num_calls = next_id as usize;
}

fn assign_call_ids_block(block: &mut IrBlock, next_id: &mut u32) {
    for stmt in &mut block.stmts {
        assign_call_ids_stmt(stmt, next_id);
    }
}

fn assign_call_ids_stmt(stmt: &mut IrStmt, next_id: &mut u32) {
    match stmt {
        IrStmt::Do(b) => assign_call_ids_block(b, next_id),
        IrStmt::Assign { targets, values } => {
            targets.iter_mut().for_each(|lv| assign_call_ids_lvalue(lv, next_id));
            values.iter_mut().for_each(|e| assign_call_ids_expr(e, next_id));
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter_mut().for_each(|e| assign_call_ids_expr(e, next_id));
        }
        IrStmt::Call(call) => assign_call_ids_call(call, next_id),
        IrStmt::If { branches, else_block } => {
            branches.iter_mut().for_each(|(c, b)| {
                assign_call_ids_expr(c, next_id);
                assign_call_ids_block(b, next_id);
            });
            if let Some(eb) = else_block {
                assign_call_ids_block(eb, next_id);
            }
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            assign_call_ids_expr(cond, next_id);
            assign_call_ids_block(body, next_id);
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            [start, stop].into_iter().chain(step).for_each(|e| assign_call_ids_expr(e, next_id));
            assign_call_ids_block(body, next_id);
        }
        IrStmt::ForIn { iters, body, .. } => {
            iters.iter_mut().for_each(|e| assign_call_ids_expr(e, next_id));
            assign_call_ids_block(body, next_id);
        }
        IrStmt::Break => {}
    }
}

fn assign_call_ids_lvalue(lv: &mut IrLValue, next_id: &mut u32) {
    match lv {
        IrLValue::Field { table, .. } => assign_call_ids_expr(table, next_id),
        IrLValue::Index { table, key } => {
            assign_call_ids_expr(table, next_id);
            assign_call_ids_expr(key, next_id);
        }
        _ => {}
    }
}

fn assign_call_ids_call(call: &mut IrCall, next_id: &mut u32) {
    call.id = *next_id;
    *next_id += 1;
    assign_call_ids_expr(&mut call.callee, next_id);
    call.args.iter_mut().for_each(|a| assign_call_ids_expr(a, next_id));
}

fn assign_call_ids_expr(expr: &mut IrExpr, next_id: &mut u32) {
    match expr {
        IrExpr::Unary { expr: inner, .. } | IrExpr::Field { table: inner, .. } => {
            assign_call_ids_expr(inner, next_id);
        }
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            assign_call_ids_expr(left, next_id);
            assign_call_ids_expr(right, next_id);
        }
        IrExpr::Call(call) => assign_call_ids_call(call, next_id),
        IrExpr::Table { fields, .. } => fields.iter_mut().for_each(|f| match f {
            IrTableField::Positional(e) | IrTableField::Named(_, e) => assign_call_ids_expr(e, next_id),
            IrTableField::Indexed(k, v) => {
                assign_call_ids_expr(k, next_id);
                assign_call_ids_expr(v, next_id);
            }
        }),
        _ => {}
    }
}
