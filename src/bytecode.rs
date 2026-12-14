use crate::ast::*;
use crate::checker::{self, Signatures};
use crate::error::{CompileError, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct StructValue {
    pub name: String,
    pub fields: Vec<(String, Value)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Void,
    /// Reference semantics: cloning a Value aliases the same array.
    Array(Rc<RefCell<Vec<Value>>>),
    Struct(Rc<RefCell<StructValue>>),
    Enum(Rc<RefCell<EnumValue>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnumValue {
    pub enum_name: String,
    pub variant: String,
    pub values: Vec<Value>,
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Bool(_) => "bool",
            Value::Str(_) => "string",
            Value::Void => "void",
            Value::Array(_) => "array",
            Value::Struct(_) => "struct",
            Value::Enum(_) => "enum",
        }
    }
    fn truthy(&self) -> Result<bool> {
        match self {
            Value::Bool(b) => Ok(*b),
            other => Err(CompileError::new(format!(
                "runtime error: expected bool, got {}",
                other.type_name()
            ))),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(v) => write!(f, "{v}"),
            Value::Float(v) => write!(f, "{}", format_float(*v)),
            Value::Bool(v) => write!(f, "{v}"),
            Value::Str(s) => write!(f, "{s}"),
            Value::Void => write!(f, "()"),
            Value::Array(items) => {
                let items = items.borrow();
                let parts: Vec<String> = items.iter().map(|v| v.to_string()).collect();
                write!(f, "[{}]", parts.join(", "))
            }
            Value::Struct(st) => {
                let st = st.borrow();
                let parts: Vec<String> =
                    st.fields.iter().map(|(n, v)| format!("{n}: {v}")).collect();
                write!(f, "{} {{ {} }}", st.name, parts.join(", "))
            }
            Value::Enum(en) => {
                let en = en.borrow();
                if en.values.is_empty() {
                    write!(f, "{}::{}", en.enum_name, en.variant)
                } else {
                    let parts: Vec<String> =
                        en.values.iter().map(|v| v.to_string()).collect();
                    write!(f, "{}::{}({})", en.enum_name, en.variant, parts.join(", "))
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Instr {
    Const(Value),
    Load(usize),
    Store(usize),
    Pop,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Neg,
    Not,
    Jump(usize),
    JumpIfFalse(usize),
    Call(String, usize),
    Return,
    Print,
    Len,
    ToInt,
    ToFloat,
    MakeArray(usize),
    ArrayClone,
    Index,
    IndexStore,
    MakeStruct(String, Vec<String>),
    GetField(String),
    SetField(String),
    ArrayPush,
    ArrayPop,
    Builtin(String, usize),
    MakeEnum(String, String, usize),
    EnumIs(String),
    EnumPayload(usize),
}

impl fmt::Display for Instr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Instr::Const(v) => match v {
                Value::Str(s) => write!(f, "CONST \"{}\"", escape_string(s)),
                other => write!(f, "CONST {other}"),
            },
            Instr::Load(slot) => write!(f, "LOAD {slot}"),
            Instr::Store(slot) => write!(f, "STORE {slot}"),
            Instr::Pop => write!(f, "POP"),
            Instr::Add => write!(f, "ADD"),
            Instr::Sub => write!(f, "SUB"),
            Instr::Mul => write!(f, "MUL"),
            Instr::Div => write!(f, "DIV"),
            Instr::Mod => write!(f, "MOD"),
            Instr::Eq => write!(f, "EQ"),
            Instr::Ne => write!(f, "NE"),
            Instr::Lt => write!(f, "LT"),
            Instr::Le => write!(f, "LE"),
            Instr::Gt => write!(f, "GT"),
            Instr::Ge => write!(f, "GE"),
            Instr::Neg => write!(f, "NEG"),
            Instr::Not => write!(f, "NOT"),
            Instr::Jump(addr) => write!(f, "JUMP {addr}"),
            Instr::JumpIfFalse(addr) => write!(f, "JUMP_IF_FALSE {addr}"),
            Instr::Call(name, argc) => write!(f, "CALL {name} {argc}"),
            Instr::Return => write!(f, "RETURN"),
            Instr::Print => write!(f, "PRINT"),
            Instr::Len => write!(f, "LEN"),
            Instr::ToInt => write!(f, "TO_INT"),
            Instr::ToFloat => write!(f, "TO_FLOAT"),
            Instr::MakeArray(n) => write!(f, "MAKE_ARRAY {n}"),
            Instr::ArrayClone => write!(f, "ARRAY_CLONE"),
            Instr::Index => write!(f, "INDEX"),
            Instr::IndexStore => write!(f, "INDEX_STORE"),
            Instr::MakeStruct(name, fields) => {
                write!(f, "MAKE_STRUCT {name} {{ {} }}", fields.join(", "))
            }
            Instr::GetField(field) => write!(f, "GET_FIELD {field}"),
            Instr::SetField(field) => write!(f, "SET_FIELD {field}"),
            Instr::ArrayPush => write!(f, "ARRAY_PUSH"),
            Instr::ArrayPop => write!(f, "ARRAY_POP"),
            Instr::Builtin(name, argc) => write!(f, "BUILTIN {name} {argc}"),
            Instr::MakeEnum(enum_name, variant, count) => {
                write!(f, "MAKE_ENUM {enum_name}::{variant}({count})")
            }
            Instr::EnumIs(variant) => write!(f, "ENUM_IS {variant}"),
            Instr::EnumPayload(index) => write!(f, "ENUM_PAYLOAD {index}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CompiledFunction {
    pub name: String,
    pub arity: usize,
    pub locals: usize,
    pub code: Vec<Instr>,
}

#[derive(Clone, Debug)]
pub struct BytecodeProgram {
    pub functions: HashMap<String, CompiledFunction>,
    pub order: Vec<String>,
}

impl BytecodeProgram {
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for name in &self.order {
            let f = &self.functions[name];
            out.push_str(&format!(
                "fn {} (arity {}, locals {})\n",
                f.name, f.arity, f.locals
            ));
            for (addr, instr) in f.code.iter().enumerate() {
                out.push_str(&format!("  {addr:04}  {instr}\n"));
            }
            out.push('\n');
        }
        out
    }
}

struct LoopContext {
    breaks: Vec<usize>,
    continues: Vec<usize>,
    /// For `for` loops the continue target is the increment, which is
    /// only known after the body; for `while` it is the condition.
    continue_target: Option<usize>,
}

struct FnCompiler {
    code: Vec<Instr>,
    scopes: Vec<HashMap<String, usize>>,
    next_slot: usize,
    loops: Vec<LoopContext>,
}

impl FnCompiler {
    fn emit(&mut self, instr: Instr) -> usize {
        self.code.push(instr);
        self.code.len() - 1
    }
    fn here(&self) -> usize {
        self.code.len()
    }
    fn patch_jump(&mut self, at: usize, target: usize) {
        match &mut self.code[at] {
            Instr::Jump(addr) | Instr::JumpIfFalse(addr) => *addr = target,
            other => panic!("patch_jump on non-jump instruction {other:?}"),
        }
    }
    fn declare(&mut self, name: &str) -> usize {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.scopes
            .last_mut()
            .expect("scope")
            .insert(name.to_string(), slot);
        slot
    }
    fn lookup(&self, name: &str) -> Result<usize> {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.get(name) {
                return Ok(*slot);
            }
        }
        Err(CompileError::new(format!("undefined variable `{name}`")))
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<()> {
        self.scopes.push(HashMap::new());
        let mut result = Ok(());
        for stmt in stmts {
            if let Err(e) = self.stmt(stmt) {
                result = Err(e);
                break;
            }
        }
        self.scopes.pop();
        result
    }

    fn stmt(&mut self, stmt: &Stmt) -> Result<()> {
        match stmt {
            Stmt::Let { name, init, .. } => {
                self.expr(init)?;
                let slot = self.declare(name);
                self.emit(Instr::Store(slot));
            }
            Stmt::Assign { name, expr } => {
                self.expr(expr)?;
                let slot = self.lookup(name)?;
                self.emit(Instr::Store(slot));
            }
            Stmt::IndexAssign { target, index, expr } => {
                self.expr(target)?;
                self.expr(index)?;
                self.expr(expr)?;
                self.emit(Instr::IndexStore);
            }
            Stmt::FieldAssign { target, field, expr } => {
                self.expr(target)?;
                self.expr(expr)?;
                self.emit(Instr::SetField(field.clone()));
            }
            Stmt::Print(expr) => {
                self.expr(expr)?;
                self.emit(Instr::Print);
            }
            Stmt::Return(expr) => {
                match expr {
                    Some(expr) => self.expr(expr)?,
                    None => {
                        self.emit(Instr::Const(Value::Void));
                    }
                }
                self.emit(Instr::Return);
            }
            Stmt::If { cond, then_block, else_block } => {
                self.expr(cond)?;
                let jump_else = self.emit(Instr::JumpIfFalse(usize::MAX));
                self.block(then_block)?;
                if let Some(else_block) = else_block {
                    let jump_end = self.emit(Instr::Jump(usize::MAX));
                    let else_start = self.here();
                    self.patch_jump(jump_else, else_start);
                    self.block(else_block)?;
                    let end = self.here();
                    self.patch_jump(jump_end, end);
                } else {
                    let end = self.here();
                    self.patch_jump(jump_else, end);
                }
            }
            Stmt::While { cond, body } => {
                let loop_start = self.here();
                self.expr(cond)?;
                let jump_end = self.emit(Instr::JumpIfFalse(usize::MAX));
                self.loops.push(LoopContext {
                    breaks: Vec::new(),
                    continues: Vec::new(),
                    continue_target: Some(loop_start),
                });
                self.block(body)?;
                let ctx = self.loops.pop().expect("loop context");
                self.emit(Instr::Jump(loop_start));
                let end = self.here();
                self.patch_jump(jump_end, end);
                for at in ctx.breaks {
                    self.patch_jump(at, end);
                }
            }
            Stmt::For { var, start, end, body } => {
                // let var = start; let end_slot = end;
                // while var < end_slot { body; var = var + 1; }
                self.scopes.push(HashMap::new());
                self.expr(start)?;
                let var_slot = self.declare(var);
                self.emit(Instr::Store(var_slot));
                self.expr(end)?;
                let end_slot = self.next_slot;
                self.next_slot += 1;
                self.emit(Instr::Store(end_slot));
                let loop_start = self.here();
                self.emit(Instr::Load(var_slot));
                self.emit(Instr::Load(end_slot));
                self.emit(Instr::Lt);
                let jump_end = self.emit(Instr::JumpIfFalse(usize::MAX));
                self.loops.push(LoopContext {
                    breaks: Vec::new(),
                    continues: Vec::new(),
                    continue_target: None,
                });
                let body_result = self.block(body);
                let ctx = self.loops.pop().expect("loop context");
                body_result?;
                let increment = self.here();
                for at in ctx.continues {
                    self.patch_jump(at, increment);
                }
                self.emit(Instr::Load(var_slot));
                self.emit(Instr::Const(Value::Int(1)));
                self.emit(Instr::Add);
                self.emit(Instr::Store(var_slot));
                self.emit(Instr::Jump(loop_start));
                let end_addr = self.here();
                self.patch_jump(jump_end, end_addr);
                for at in ctx.breaks {
                    self.patch_jump(at, end_addr);
                }
                self.scopes.pop();
            }
            Stmt::ForEach { var, iterable, body } => {
                // Snapshot semantics: iterate a shallow copy taken at
                // loop entry, so pushing inside the body does not
                // extend the iteration on any target.
                self.scopes.push(HashMap::new());
                self.expr(iterable)?;
                self.emit(Instr::ArrayClone);
                let array_slot = self.next_slot;
                self.next_slot += 1;
                self.emit(Instr::Store(array_slot));
                self.emit(Instr::Const(Value::Int(0)));
                let index_slot = self.next_slot;
                self.next_slot += 1;
                self.emit(Instr::Store(index_slot));
                let var_slot = self.declare(var);
                let loop_start = self.here();
                self.emit(Instr::Load(index_slot));
                self.emit(Instr::Load(array_slot));
                self.emit(Instr::Len);
                self.emit(Instr::Lt);
                let jump_end = self.emit(Instr::JumpIfFalse(usize::MAX));
                self.emit(Instr::Load(array_slot));
                self.emit(Instr::Load(index_slot));
                self.emit(Instr::Index);
                self.emit(Instr::Store(var_slot));
                self.loops.push(LoopContext {
                    breaks: Vec::new(),
                    continues: Vec::new(),
                    continue_target: None,
                });
                let body_result = self.block(body);
                let ctx = self.loops.pop().expect("loop context");
                body_result?;
                let increment = self.here();
                for at in ctx.continues {
                    self.patch_jump(at, increment);
                }
                self.emit(Instr::Load(index_slot));
                self.emit(Instr::Const(Value::Int(1)));
                self.emit(Instr::Add);
                self.emit(Instr::Store(index_slot));
                self.emit(Instr::Jump(loop_start));
                let end_addr = self.here();
                self.patch_jump(jump_end, end_addr);
                for at in ctx.breaks {
                    self.patch_jump(at, end_addr);
                }
                self.scopes.pop();
            }
            Stmt::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                let scrut_slot = self.next_slot;
                self.next_slot += 1;
                self.emit(Instr::Store(scrut_slot));
                let mut end_jumps = Vec::new();
                for arm in arms {
                    let next_jump = match &arm.pattern {
                        Pattern::Wildcard => None,
                        Pattern::Variant { variant, .. } => {
                            self.emit(Instr::Load(scrut_slot));
                            self.emit(Instr::EnumIs(variant.clone()));
                            Some(self.emit(Instr::JumpIfFalse(usize::MAX)))
                        }
                    };
                    self.scopes.push(HashMap::new());
                    if let Pattern::Variant { bindings, .. } = &arm.pattern {
                        for (index, binding) in bindings.iter().enumerate() {
                            if binding == "_" {
                                continue;
                            }
                            self.emit(Instr::Load(scrut_slot));
                            self.emit(Instr::EnumPayload(index));
                            let slot = self.declare(binding);
                            self.emit(Instr::Store(slot));
                        }
                    }
                    let body_result = self.block(&arm.body);
                    self.scopes.pop();
                    body_result?;
                    end_jumps.push(self.emit(Instr::Jump(usize::MAX)));
                    if let Some(next_jump) = next_jump {
                        let next_addr = self.here();
                        self.patch_jump(next_jump, next_addr);
                    }
                }
                let end_addr = self.here();
                for at in end_jumps {
                    self.patch_jump(at, end_addr);
                }
            }
            Stmt::Break => {
                let at = self.emit(Instr::Jump(usize::MAX));
                self.loops
                    .last_mut()
                    .ok_or_else(|| CompileError::new("`break` outside of a loop"))?
                    .breaks
                    .push(at);
            }
            Stmt::Continue => {
                let ctx = self
                    .loops
                    .last_mut()
                    .ok_or_else(|| CompileError::new("`continue` outside of a loop"))?;
                match ctx.continue_target {
                    Some(target) => {
                        self.emit(Instr::Jump(target));
                    }
                    None => {
                        let at = self.emit(Instr::Jump(usize::MAX));
                        self.loops.last_mut().expect("loop").continues.push(at);
                    }
                }
            }
            Stmt::Expr(expr) => {
                self.expr(expr)?;
                self.emit(Instr::Pop);
            }
            Stmt::Block(stmts) => self.block(stmts)?,
        }
        Ok(())
    }

    fn expr(&mut self, expr: &Expr) -> Result<()> {
        match expr {
            Expr::Int(v) => {
                self.emit(Instr::Const(Value::Int(*v)));
            }
            Expr::Float(v) => {
                self.emit(Instr::Const(Value::Float(*v)));
            }
            Expr::Bool(v) => {
                self.emit(Instr::Const(Value::Bool(*v)));
            }
            Expr::Str(s) => {
                self.emit(Instr::Const(Value::Str(s.clone())));
            }
            Expr::Var(name) => {
                let slot = self.lookup(name)?;
                self.emit(Instr::Load(slot));
            }
            Expr::Unary { op, expr } => {
                self.expr(expr)?;
                self.emit(match op {
                    UnOp::Neg => Instr::Neg,
                    UnOp::Not => Instr::Not,
                });
            }
            Expr::Binary { op, left, right } => match op {
                BinOp::And => {
                    // short-circuit: false && _ == false
                    self.expr(left)?;
                    let jump_false = self.emit(Instr::JumpIfFalse(usize::MAX));
                    self.expr(right)?;
                    let jump_end = self.emit(Instr::Jump(usize::MAX));
                    let false_addr = self.here();
                    self.patch_jump(jump_false, false_addr);
                    self.emit(Instr::Const(Value::Bool(false)));
                    let end = self.here();
                    self.patch_jump(jump_end, end);
                }
                BinOp::Or => {
                    self.expr(left)?;
                    let jump_rhs = self.emit(Instr::JumpIfFalse(usize::MAX));
                    self.emit(Instr::Const(Value::Bool(true)));
                    let jump_end = self.emit(Instr::Jump(usize::MAX));
                    let rhs_addr = self.here();
                    self.patch_jump(jump_rhs, rhs_addr);
                    self.expr(right)?;
                    let end = self.here();
                    self.patch_jump(jump_end, end);
                }
                _ => {
                    self.expr(left)?;
                    self.expr(right)?;
                    self.emit(match op {
                        BinOp::Add => Instr::Add,
                        BinOp::Sub => Instr::Sub,
                        BinOp::Mul => Instr::Mul,
                        BinOp::Div => Instr::Div,
                        BinOp::Mod => Instr::Mod,
                        BinOp::Eq => Instr::Eq,
                        BinOp::Ne => Instr::Ne,
                        BinOp::Lt => Instr::Lt,
                        BinOp::Le => Instr::Le,
                        BinOp::Gt => Instr::Gt,
                        BinOp::Ge => Instr::Ge,
                        BinOp::And | BinOp::Or => unreachable!(),
                    });
                }
            },
            Expr::Lambda { .. } | Expr::CallExpr { .. } => {
                return Err(crate::error::CompileError::new(
                    "internal error: closure was not lowered before this stage",
                ))
            }
            Expr::Call { name, args, .. } => {
                for arg in args {
                    self.expr(arg)?;
                }
                match name.as_str() {
                    "len" => {
                        self.emit(Instr::Len);
                    }
                    "int" => {
                        self.emit(Instr::ToInt);
                    }
                    "float" => {
                        self.emit(Instr::ToFloat);
                    }
                    "push" => {
                        self.emit(Instr::ArrayPush);
                        self.emit(Instr::Const(Value::Void));
                    }
                    "pop" => {
                        self.emit(Instr::ArrayPop);
                    }
                    name if crate::checker::is_builtin(name) => {
                        self.emit(Instr::Builtin(name.to_string(), args.len()));
                    }
                    _ => {
                        self.emit(Instr::Call(name.clone(), args.len()));
                    }
                }
            }
            Expr::ArrayLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem)?;
                }
                self.emit(Instr::MakeArray(elems.len()));
            }
            Expr::Index { target, index } => {
                self.expr(target)?;
                self.expr(index)?;
                self.emit(Instr::Index);
            }
            Expr::Field { target, field } => {
                self.expr(target)?;
                self.emit(Instr::GetField(field.clone()));
            }
            Expr::EnumLit { enum_name, variant, args, .. } => {
                for arg in args {
                    self.expr(arg)?;
                }
                self.emit(Instr::MakeEnum(
                    enum_name.clone(),
                    variant.clone(),
                    args.len(),
                ));
            }
            Expr::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                let scrut_slot = self.next_slot;
                self.next_slot += 1;
                self.emit(Instr::Store(scrut_slot));
                let mut end_jumps = Vec::new();
                for arm in arms {
                    let next_jump = match &arm.pattern {
                        Pattern::Wildcard => None,
                        Pattern::Variant { variant, .. } => {
                            self.emit(Instr::Load(scrut_slot));
                            self.emit(Instr::EnumIs(variant.clone()));
                            Some(self.emit(Instr::JumpIfFalse(usize::MAX)))
                        }
                    };
                    self.scopes.push(HashMap::new());
                    if let Pattern::Variant { bindings, .. } = &arm.pattern {
                        for (index, binding) in bindings.iter().enumerate() {
                            if binding == "_" {
                                continue;
                            }
                            self.emit(Instr::Load(scrut_slot));
                            self.emit(Instr::EnumPayload(index));
                            let slot = self.declare(binding);
                            self.emit(Instr::Store(slot));
                        }
                    }
                    let arm_result = self.expr(&arm.expr);
                    self.scopes.pop();
                    arm_result?;
                    end_jumps.push(self.emit(Instr::Jump(usize::MAX)));
                    if let Some(next_jump) = next_jump {
                        let next_addr = self.here();
                        self.patch_jump(next_jump, next_addr);
                    }
                }
                let end_addr = self.here();
                for at in end_jumps {
                    self.patch_jump(at, end_addr);
                }
            }
            Expr::StructLit { name, fields, .. } => {
                for (_, value) in fields {
                    self.expr(value)?;
                }
                self.emit(Instr::MakeStruct(
                    name.clone(),
                    fields.iter().map(|(n, _)| n.clone()).collect(),
                ));
            }
        }
        Ok(())
    }
}

pub fn compile(program: &Program) -> Result<BytecodeProgram> {
    let mut functions = HashMap::new();
    let mut order = Vec::new();
    for f in &program.functions {
        let mut compiler = FnCompiler {
            code: Vec::new(),
            scopes: vec![HashMap::new()],
            next_slot: 0,
            loops: Vec::new(),
        };
        for (pname, _) in &f.params {
            compiler.declare(pname);
        }
        for stmt in &f.body {
            compiler.stmt(stmt)?;
        }
        // Implicit return for void functions / fall-through safety.
        compiler.emit(Instr::Const(Value::Void));
        compiler.emit(Instr::Return);
        order.push(f.name.clone());
        functions.insert(
            f.name.clone(),
            CompiledFunction {
                name: f.name.clone(),
                arity: f.params.len(),
                locals: compiler.next_slot,
                code: compiler.code,
            },
        );
    }
    Ok(BytecodeProgram { functions, order })
}

const MAX_CALL_DEPTH: usize = 10_000;
const MAX_STEPS: u64 = 1_000_000_000;

pub struct Vm<'a> {
    program: &'a BytecodeProgram,
    pub output: String,
    depth: usize,
    steps: u64,
    pub args: Vec<String>,
    stdin: std::io::BufReader<std::io::Stdin>,
}

impl<'a> Vm<'a> {
    pub fn new(program: &'a BytecodeProgram) -> Self {
        Vm {
            program,
            output: String::new(),
            depth: 0,
            steps: 0,
            args: Vec::new(),
            stdin: std::io::BufReader::new(std::io::stdin()),
        }
    }

    pub fn run_main(&mut self) -> Result<Value> {
        self.call("main", Vec::new())
    }

    fn call(&mut self, name: &str, args: Vec<Value>) -> Result<Value> {
        if self.depth >= MAX_CALL_DEPTH {
            return Err(CompileError::new(format!(
                "runtime error: maximum call depth ({MAX_CALL_DEPTH}) exceeded in `{name}` (infinite recursion?)"
            )));
        }
        let function = self
            .program
            .functions
            .get(name)
            .ok_or_else(|| CompileError::new(format!("undefined function `{name}`")))?;
        if args.len() != function.arity {
            return Err(CompileError::new(format!(
                "function `{name}` takes {} argument(s), got {}",
                function.arity,
                args.len()
            )));
        }
        // Clone the code so the borrow of self.program does not fight
        // the mutable borrow of self during recursive calls. Programs
        // here are small; clarity beats micro-optimization.
        let code = function.code.clone();
        let locals_count = function.locals;
        let mut locals = vec![Value::Void; locals_count];
        for (i, arg) in args.into_iter().enumerate() {
            locals[i] = arg;
        }
        let mut stack: Vec<Value> = Vec::new();
        let mut ip = 0usize;
        self.depth += 1;
        let result = self.execute(&code, &mut locals, &mut stack, &mut ip);
        self.depth -= 1;
        result
    }

    fn pop(stack: &mut Vec<Value>) -> Result<Value> {
        stack
            .pop()
            .ok_or_else(|| CompileError::new("runtime error: stack underflow (compiler bug)"))
    }

    fn execute(
        &mut self,
        code: &[Instr],
        locals: &mut [Value],
        stack: &mut Vec<Value>,
        ip: &mut usize,
    ) -> Result<Value> {
        while *ip < code.len() {
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return Err(CompileError::new(
                    "runtime error: step limit exceeded (infinite loop?)",
                ));
            }
            let instr = &code[*ip];
            *ip += 1;
            match instr {
                Instr::Const(v) => stack.push(v.clone()),
                Instr::Load(slot) => stack.push(locals[*slot].clone()),
                Instr::Store(slot) => {
                    let v = Self::pop(stack)?;
                    locals[*slot] = v;
                }
                Instr::Pop => {
                    Self::pop(stack)?;
                }
                Instr::Add | Instr::Sub | Instr::Mul | Instr::Div | Instr::Mod => {
                    let right = Self::pop(stack)?;
                    let left = Self::pop(stack)?;
                    stack.push(arithmetic(instr, left, right)?);
                }
                Instr::Eq | Instr::Ne | Instr::Lt | Instr::Le | Instr::Gt | Instr::Ge => {
                    let right = Self::pop(stack)?;
                    let left = Self::pop(stack)?;
                    stack.push(Value::Bool(compare(instr, &left, &right)?));
                }
                Instr::Neg => {
                    let v = Self::pop(stack)?;
                    stack.push(match v {
                        Value::Int(n) => Value::Int(n.wrapping_neg()),
                        Value::Float(n) => Value::Float(-n),
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: cannot negate {}",
                                other.type_name()
                            )))
                        }
                    });
                }
                Instr::Not => {
                    let v = Self::pop(stack)?;
                    stack.push(Value::Bool(!v.truthy()?));
                }
                Instr::Jump(addr) => *ip = *addr,
                Instr::JumpIfFalse(addr) => {
                    let v = Self::pop(stack)?;
                    if !v.truthy()? {
                        *ip = *addr;
                    }
                }
                Instr::Call(name, argc) => {
                    let mut args = Vec::with_capacity(*argc);
                    for _ in 0..*argc {
                        args.push(Self::pop(stack)?);
                    }
                    args.reverse();
                    let result = self.call(name, args)?;
                    stack.push(result);
                }
                Instr::Return => {
                    return Self::pop(stack);
                }
                Instr::Print => {
                    let v = Self::pop(stack)?;
                    self.output.push_str(&format!("{v}\n"));
                }
                Instr::Len => {
                    let v = Self::pop(stack)?;
                    match v {
                        // len() of a string is its UTF-8 byte length
                        // on every target.
                        Value::Str(s) => stack.push(Value::Int(s.len() as i64)),
                        Value::Array(items) => {
                            stack.push(Value::Int(items.borrow().len() as i64))
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: len() expects string, got {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::ToInt => {
                    let v = Self::pop(stack)?;
                    stack.push(match v {
                        Value::Int(n) => Value::Int(n),
                        Value::Float(n) => Value::Int(n as i64),
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: int() expects a number, got {}",
                                other.type_name()
                            )))
                        }
                    });
                }
                Instr::ToFloat => {
                    let v = Self::pop(stack)?;
                    stack.push(match v {
                        Value::Int(n) => Value::Float(n as f64),
                        Value::Float(n) => Value::Float(n),
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: float() expects a number, got {}",
                                other.type_name()
                            )))
                        }
                    });
                }
                Instr::MakeArray(count) => {
                    let mut items = Vec::with_capacity(*count);
                    for _ in 0..*count {
                        items.push(Self::pop(stack)?);
                    }
                    items.reverse();
                    stack.push(Value::Array(Rc::new(RefCell::new(items))));
                }
                Instr::ArrayClone => {
                    let v = Self::pop(stack)?;
                    match v {
                        Value::Array(items) => {
                            let copy = items.borrow().clone();
                            stack.push(Value::Array(Rc::new(RefCell::new(copy))));
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: expected array, got {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::Index => {
                    let index = Self::pop(stack)?;
                    let target = Self::pop(stack)?;
                    stack.push(index_value(&target, &index)?);
                }
                Instr::IndexStore => {
                    let value = Self::pop(stack)?;
                    let index = Self::pop(stack)?;
                    let target = Self::pop(stack)?;
                    index_store(&target, &index, value)?;
                }
                Instr::MakeStruct(name, field_names) => {
                    let mut values = Vec::with_capacity(field_names.len());
                    for _ in 0..field_names.len() {
                        values.push(Self::pop(stack)?);
                    }
                    values.reverse();
                    let fields = field_names.iter().cloned().zip(values).collect();
                    stack.push(Value::Struct(Rc::new(RefCell::new(StructValue {
                        name: name.clone(),
                        fields,
                    }))));
                }
                Instr::GetField(field) => {
                    let target = Self::pop(stack)?;
                    match target {
                        Value::Struct(st) => {
                            let st = st.borrow();
                            let value = st
                                .fields
                                .iter()
                                .find(|(n, _)| n == field)
                                .map(|(_, v)| v.clone())
                                .ok_or_else(|| {
                                    CompileError::new(format!(
                                        "runtime error: {} has no field `{field}`",
                                        st.name
                                    ))
                                })?;
                            stack.push(value);
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: field access on {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::SetField(field) => {
                    let value = Self::pop(stack)?;
                    let target = Self::pop(stack)?;
                    match target {
                        Value::Struct(st) => {
                            let mut st = st.borrow_mut();
                            let struct_name = st.name.clone();
                            let slot = st
                                .fields
                                .iter_mut()
                                .find(|(n, _)| n == field)
                                .ok_or_else(|| {
                                    CompileError::new(format!(
                                        "runtime error: {struct_name} has no field `{field}`"
                                    ))
                                })?;
                            slot.1 = value;
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: field assignment on {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::ArrayPush => {
                    let value = Self::pop(stack)?;
                    let target = Self::pop(stack)?;
                    match target {
                        Value::Array(items) => items.borrow_mut().push(value),
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: push() on {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::Builtin(name, argc) => {
                    let mut args = Vec::with_capacity(*argc);
                    for _ in 0..*argc {
                        args.push(Self::pop(stack)?);
                    }
                    args.reverse();
                    let result = self.builtin(name, args)?;
                    stack.push(result);
                }
                Instr::MakeEnum(enum_name, variant, count) => {
                    let mut values = Vec::with_capacity(*count);
                    for _ in 0..*count {
                        values.push(Self::pop(stack)?);
                    }
                    values.reverse();
                    stack.push(Value::Enum(Rc::new(RefCell::new(EnumValue {
                        enum_name: enum_name.clone(),
                        variant: variant.clone(),
                        values,
                    }))));
                }
                Instr::EnumIs(variant) => {
                    let target = Self::pop(stack)?;
                    match target {
                        Value::Enum(en) => {
                            let is = en.borrow().variant == *variant;
                            stack.push(Value::Bool(is));
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: match on {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::EnumPayload(index) => {
                    let target = Self::pop(stack)?;
                    match target {
                        Value::Enum(en) => {
                            let value = en.borrow().values.get(*index).cloned().ok_or_else(
                                || {
                                    CompileError::new(
                                        "runtime error: enum payload out of range",
                                    )
                                },
                            )?;
                            stack.push(value);
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: enum payload of {}",
                                other.type_name()
                            )))
                        }
                    }
                }
                Instr::ArrayPop => {
                    let target = Self::pop(stack)?;
                    match target {
                        Value::Array(items) => {
                            let value = items.borrow_mut().pop().ok_or_else(|| {
                                CompileError::new("runtime error: pop from empty array")
                            })?;
                            stack.push(value);
                        }
                        other => {
                            return Err(CompileError::new(format!(
                                "runtime error: pop() on {}",
                                other.type_name()
                            )))
                        }
                    }
                }
            }
        }
        Ok(Value::Void)
    }
}

fn arithmetic(instr: &Instr, left: Value, right: Value) -> Result<Value> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(match instr {
            Instr::Add => a.wrapping_add(b),
            Instr::Sub => a.wrapping_sub(b),
            Instr::Mul => a.wrapping_mul(b),
            Instr::Div => {
                if b == 0 {
                    return Err(CompileError::new("runtime error: division by zero"));
                }
                a.wrapping_div(b)
            }
            Instr::Mod => {
                if b == 0 {
                    return Err(CompileError::new("runtime error: modulo by zero"));
                }
                a.wrapping_rem(b)
            }
            _ => unreachable!(),
        })),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(match instr {
            Instr::Add => a + b,
            Instr::Sub => a - b,
            Instr::Mul => a * b,
            Instr::Div => a / b,
            _ => {
                return Err(CompileError::new(
                    "runtime error: `%` is only defined for ints",
                ))
            }
        })),
        (Value::Str(a), Value::Str(b)) if matches!(instr, Instr::Add) => {
            Ok(Value::Str(format!("{a}{b}")))
        }
        (a, b) => Err(CompileError::new(format!(
            "runtime error: cannot apply arithmetic to {} and {}",
            a.type_name(),
            b.type_name()
        ))),
    }
}

fn compare(instr: &Instr, left: &Value, right: &Value) -> Result<bool> {
    let ordering: Option<std::cmp::Ordering> = match (left, right) {
        (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
        _ => None,
    };
    match instr {
        Instr::Eq => Ok(left == right),
        Instr::Ne => Ok(left != right),
        Instr::Lt => Ok(ordering == Some(std::cmp::Ordering::Less)),
        Instr::Le => Ok(matches!(
            ordering,
            Some(std::cmp::Ordering::Less) | Some(std::cmp::Ordering::Equal)
        )),
        Instr::Gt => Ok(ordering == Some(std::cmp::Ordering::Greater)),
        Instr::Ge => Ok(matches!(
            ordering,
            Some(std::cmp::Ordering::Greater) | Some(std::cmp::Ordering::Equal)
        )),
        _ => unreachable!(),
    }
}

fn checked_index(target: &Value, index: &Value) -> Result<(Rc<RefCell<Vec<Value>>>, usize)> {
    let items = match target {
        Value::Array(items) => items.clone(),
        other => {
            return Err(CompileError::new(format!(
                "runtime error: cannot index {}",
                other.type_name()
            )))
        }
    };
    let index = match index {
        Value::Int(n) => *n,
        other => {
            return Err(CompileError::new(format!(
                "runtime error: array index must be int, got {}",
                other.type_name()
            )))
        }
    };
    let len = items.borrow().len() as i64;
    if index < 0 || index >= len {
        return Err(CompileError::new(format!(
            "runtime error: array index {index} out of bounds (length {len})"
        )));
    }
    Ok((items, index as usize))
}

fn index_value(target: &Value, index: &Value) -> Result<Value> {
    let (items, index) = checked_index(target, index)?;
    let value = items.borrow()[index].clone();
    Ok(value)
}

fn index_store(target: &Value, index: &Value, value: Value) -> Result<()> {
    let (items, index) = checked_index(target, index)?;
    items.borrow_mut()[index] = value;
    Ok(())
}

/// Convenience: check, compile to bytecode and run `main`, returning
/// everything the program printed plus its exit value.
impl<'a> Vm<'a> {
    fn builtin(&mut self, name: &str, args: Vec<Value>) -> Result<Value> {
        fn as_str(v: &Value) -> String {
            match v {
                Value::Str(s) => s.clone(),
                _ => String::new(),
            }
        }
        fn as_int(v: &Value) -> i64 {
            match v {
                Value::Int(n) => *n,
                _ => 0,
            }
        }
        fn as_float(v: &Value) -> f64 {
            match v {
                Value::Float(n) => *n,
                Value::Int(n) => *n as f64,
                _ => 0.0,
            }
        }
        let result = match name {
            "args" => Value::Array(Rc::new(RefCell::new(
                self.args.iter().cloned().map(Value::Str).collect(),
            ))),
            "read_line" => {
                use std::io::BufRead;
                // Read raw bytes and decode lossily: invalid UTF-8
                // becomes U+FFFD instead of an error / empty line.
                // EOF yields "".
                let mut bytes = Vec::new();
                let _ = self.stdin.read_until(b'\n', &mut bytes);
                let mut line = String::from_utf8_lossy(&bytes).into_owned();
                while line.ends_with('\n') || line.ends_with('\r') {
                    line.pop();
                }
                Value::Str(line)
            }
            "read_file" => {
                let path = as_str(&args[0]);
                match std::fs::read(&path) {
                    // Invalid UTF-8 is replaced with U+FFFD, never
                    // an error, matching args()/read_line().
                    Ok(bytes) => {
                        Value::Str(String::from_utf8_lossy(&bytes).into_owned())
                    }
                    Err(e) => {
                        return Err(CompileError::new(format!(
                            "runtime error: cannot read file `{path}`: {e}"
                        )))
                    }
                }
            }
            "write_file" => {
                let path = as_str(&args[0]);
                let contents = as_str(&args[1]);
                match std::fs::write(&path, contents) {
                    Ok(()) => Value::Void,
                    Err(e) => {
                        return Err(CompileError::new(format!(
                            "runtime error: cannot write file `{path}`: {e}"
                        )))
                    }
                }
            }
            "exit" => {
                return Err(CompileError::new(format!(
                    "__uni_exit__:{}",
                    as_int(&args[0])
                )))
            }
            "parse_int" => Value::Int(
                as_str(&args[0]).trim().parse::<i64>().unwrap_or(0),
            ),
            "parse_float" => Value::Float(
                as_str(&args[0]).trim().parse::<f64>().unwrap_or(f64::NAN),
            ),
            "to_string" => Value::Str(match &args[0] {
                Value::Str(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Int(n) => n.to_string(),
                Value::Float(n) => format_float(*n),
                other => other.to_string(),
            }),
            "substr" => {
                let s = as_str(&args[0]);
                let bytes = s.as_bytes();
                let start = as_int(&args[1]).clamp(0, bytes.len() as i64) as usize;
                let len = as_int(&args[2]).max(0) as usize;
                let end = (start + len).min(bytes.len());
                Value::Str(String::from_utf8_lossy(&bytes[start..end]).into_owned())
            }
            "char_at" => {
                let s = as_str(&args[0]);
                let i = as_int(&args[1]);
                if i < 0 || i as usize >= s.len() {
                    Value::Str(String::new())
                } else {
                    Value::Str((s.as_bytes()[i as usize] as char).to_string())
                }
            }
            "char_code" => {
                let s = as_str(&args[0]);
                let i = as_int(&args[1]);
                if i < 0 || i as usize >= s.len() {
                    Value::Int(-1)
                } else {
                    Value::Int(s.as_bytes()[i as usize] as i64)
                }
            }
            "from_char_code" => {
                let n = as_int(&args[0]);
                match u32::try_from(n).ok().and_then(char::from_u32) {
                    Some(c) => Value::Str(c.to_string()),
                    None => Value::Str(String::new()),
                }
            }
            "sqrt" => Value::Float(as_float(&args[0]).sqrt()),
            "pow" => Value::Float(as_float(&args[0]).powf(as_float(&args[1]))),
            "floor" => Value::Float(as_float(&args[0]).floor()),
            "ceil" => Value::Float(as_float(&args[0]).ceil()),
            _ => Value::Void,
        };
        Ok(result)
    }
}

pub fn run(program: &Program, sigs: &Signatures) -> Result<(String, Value)> {
    run_with_args(program, sigs, Vec::new())
}

pub fn run_with_args(
    program: &Program,
    sigs: &Signatures,
    args: Vec<String>,
) -> Result<(String, Value)> {
    let (output, result) = run_with_args_partial(program, sigs, args);
    result.map(|value| (output, value))
}

/// Like `run_with_args`, but the output printed before a runtime
/// error is preserved: the returned string holds everything the
/// program printed, whether it finished, called `exit`, or failed.
/// Callers (the CLI) print that output to stdout and report the
/// error separately, matching the other targets where printed
/// output reaches the terminal before the process exits nonzero.
///
/// The VM runs on a thread with a large stack so that the
/// documented call-depth limit (`MAX_CALL_DEPTH`) is reached and
/// reported as a clean runtime error instead of overflowing the
/// host stack (SIGABRT) first, even in debug builds.
pub fn run_with_args_partial(
    program: &Program,
    sigs: &Signatures,
    args: Vec<String>,
) -> (String, Result<Value>) {
    let _ = sigs;
    // `Program` is plain data (Send/Sync); the VM itself uses `Rc`
    // and is created and dropped inside the thread. Only the output
    // string, the error, and a plain-data copy of the exit value
    // cross back.
    let outcome = std::thread::scope(|scope| {
        let spawned = std::thread::Builder::new()
            .name("unic-vm".to_string())
            .stack_size(VM_STACK_SIZE)
            .spawn_scoped(scope, move || run_vm(program, args));
        match spawned {
            Ok(handle) => handle.join().unwrap_or_else(|_| {
                (
                    String::new(),
                    Err(CompileError::new(
                        "runtime error: VM thread panicked (compiler bug)",
                    )),
                )
            }),
            Err(e) => (
                String::new(),
                Err(CompileError::new(format!(
                    "runtime error: cannot start VM thread: {e}"
                ))),
            ),
        }
    });
    let (output, result) = outcome;
    (output, result.map(ExitValue::into_value))
}

/// Stack reserved for the VM thread. Virtual memory, committed on
/// use; sized so 10,000 nested Uni calls (each a `call` + `execute`
/// frame pair, larger in debug builds) fit comfortably.
const VM_STACK_SIZE: usize = 256 * 1024 * 1024;

/// Plain-data copy of a `Value` that can cross the VM thread
/// boundary (`Value` itself holds `Rc`s). `main` returns int or
/// void and `exit` yields an int, so the composite case is
/// unreachable in practice; it is stringified rather than dropped.
enum ExitValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Void,
    Other(String),
}

impl ExitValue {
    fn from_value(value: Value) -> Self {
        match value {
            Value::Int(n) => ExitValue::Int(n),
            Value::Float(n) => ExitValue::Float(n),
            Value::Bool(b) => ExitValue::Bool(b),
            Value::Str(s) => ExitValue::Str(s),
            Value::Void => ExitValue::Void,
            other => ExitValue::Other(other.to_string()),
        }
    }
    fn into_value(self) -> Value {
        match self {
            ExitValue::Int(n) => Value::Int(n),
            ExitValue::Float(n) => Value::Float(n),
            ExitValue::Bool(b) => Value::Bool(b),
            ExitValue::Str(s) | ExitValue::Other(s) => Value::Str(s),
            ExitValue::Void => Value::Void,
        }
    }
}

fn run_vm(program: &Program, args: Vec<String>) -> (String, Result<ExitValue>) {
    if let Err(e) = checker::require_main(program) {
        return (String::new(), Err(e));
    }
    let bytecode = match compile(program) {
        Ok(bytecode) => bytecode,
        Err(e) => return (String::new(), Err(e)),
    };
    let mut vm = Vm::new(&bytecode);
    vm.args = args;
    match vm.run_main() {
        Ok(result) => (vm.output, Ok(ExitValue::from_value(result))),
        Err(e) => {
            let message = e.to_string();
            if let Some(code) = message.strip_prefix("__uni_exit__:") {
                let code: i64 = code.trim().parse().unwrap_or(0);
                (vm.output, Ok(ExitValue::Int(code)))
            } else {
                // Preserve everything printed before the error.
                (vm.output, Err(e))
            }
        }
    }
}
