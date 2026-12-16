use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    Void,
    Array(Box<Type>),
    /// Named struct type; second field holds type arguments before
    /// monomorphization (empty afterwards, name is mangled).
    Struct(String, Vec<Type>),
    Enum(String, Vec<Type>),
    /// A type parameter inside a generic definition (pre-monomorphization).
    Generic(String),
    /// Function / closure type: `fn(int, string) -> bool`.
    Func(Vec<Type>, Box<Type>),
}

impl Type {
    pub fn from_name(name: &str) -> Option<Type> {
        match name {
            "int" => Some(Type::Int),
            "float" => Some(Type::Float),
            "bool" => Some(Type::Bool),
            "string" => Some(Type::Str),
            "void" => Some(Type::Void),
            _ => None,
        }
    }
    pub fn name(&self) -> String {
        match self {
            Type::Int => "int".to_string(),
            Type::Float => "float".to_string(),
            Type::Bool => "bool".to_string(),
            Type::Str => "string".to_string(),
            Type::Void => "void".to_string(),
            Type::Array(elem) => format!("{}[]", elem.name()),
            Type::Struct(name, args) | Type::Enum(name, args) => {
                if args.is_empty() {
                    name.clone()
                } else {
                    let args: Vec<String> = args.iter().map(|a| a.name()).collect();
                    format!("{name}<{}>", args.join(", "))
                }
            }
            Type::Generic(name) => name.clone(),
            Type::Func(params, ret) => {
                let params: Vec<String> = params.iter().map(|a| a.name()).collect();
                format!("fn({}) -> {}", params.join(", "), ret.name())
            }
        }
    }
    pub fn is_numeric(&self) -> bool {
        matches!(self, Type::Int | Type::Float)
    }
    pub fn is_composite(&self) -> bool {
        matches!(self, Type::Array(_) | Type::Struct(..) | Type::Enum(..) | Type::Func(..))
    }
    /// Types whose values are heap references: assignment aliases the
    /// same object, so mutation through one name is visible through
    /// the other. Strings are immutable values by contrast.
    pub fn is_reference(&self) -> bool {
        self.is_composite()
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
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
    And,
    Or,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Var(String),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        name: String,
        /// Explicit type arguments (`id::<int>(x)`), usually inferred.
        type_args: Vec<Type>,
        args: Vec<Expr>,
    },
    /// Indirect call through a closure value: `f(x)`, `handlers[i](x)`.
    CallExpr {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// Closure literal: `fn(x: int) -> int { return x + n; }`.
    Lambda {
        params: Vec<(String, Type)>,
        return_type: Type,
        body: Vec<Stmt>,
    },
    /// `[1, 2, 3]`. `elem_type` is filled in by the type checker
    /// (it is the only way to type `[]`), so back ends can rely on it
    /// after checking.
    ArrayLit {
        elems: Vec<Expr>,
        elem_type: Option<Type>,
    },
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
    },
    Field {
        target: Box<Expr>,
        field: String,
    },
    StructLit {
        name: String,
        type_args: Vec<Type>,
        fields: Vec<(String, Expr)>,
    },
    EnumLit {
        enum_name: String,
        type_args: Vec<Type>,
        variant: String,
        args: Vec<Expr>,
    },
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchExprArm>,
    },
}

impl Expr {
    /// True when evaluating the expression cannot have observable side effects.
    pub fn is_pure(&self) -> bool {
        match self {
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Var(_) => true,
            Expr::Unary { expr, .. } => expr.is_pure(),
            Expr::Binary { left, right, .. } => left.is_pure() && right.is_pure(),
            Expr::ArrayLit { elems, .. } => elems.iter().all(|e| e.is_pure()),
            Expr::Index { target, index } => target.is_pure() && index.is_pure(),
            Expr::Field { target, .. } => target.is_pure(),
            Expr::StructLit { fields, .. } => fields.iter().all(|(_, e)| e.is_pure()),
            Expr::EnumLit { args, .. } => args.iter().all(|e| e.is_pure()),
            Expr::Match { .. } => false,
            Expr::Call { .. } | Expr::CallExpr { .. } | Expr::Lambda { .. } => false,
        }
    }

    /// The root variable of a place expression (`a`, `a[i]`, `p.x`,
    /// `a[i].x`, ...), if it has one.
    pub fn root_var(&self) -> Option<&str> {
        match self {
            Expr::Var(name) => Some(name),
            Expr::Index { target, .. } => target.root_var(),
            Expr::Field { target, .. } => target.root_var(),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pattern {
    Wildcard,
    Variant {
        enum_name: String,
        variant: String,
        bindings: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchExprArm {
    pub pattern: Pattern,
    pub expr: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    Let {
        name: String,
        mutable: bool,
        ty: Option<Type>,
        init: Expr,
    },
    Assign {
        name: String,
        expr: Expr,
    },
    IndexAssign {
        target: Expr,
        index: Expr,
        expr: Expr,
    },
    FieldAssign {
        target: Expr,
        field: String,
        expr: Expr,
    },
    Print(Expr),
    Return(Option<Expr>),
    If {
        cond: Expr,
        then_block: Vec<Stmt>,
        else_block: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    For {
        var: String,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
    },
    ForEach {
        var: String,
        iterable: Expr,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    Match {
        scrutinee: Expr,
        arms: Vec<MatchArm>,
    },
    Expr(Expr),
    Block(Vec<Stmt>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub public: bool,
    pub type_params: Vec<String>,
    pub params: Vec<(String, Type)>,
    pub return_type: Type,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StructDef {
    pub name: String,
    pub public: bool,
    pub type_params: Vec<String>,
    pub fields: Vec<(String, Type)>,
}

impl StructDef {
    pub fn field_type(&self, field: &str) -> Option<&Type> {
        self.fields.iter().find(|(n, _)| n == field).map(|(_, t)| t)
    }
    pub fn field_index(&self, field: &str) -> Option<usize> {
        self.fields.iter().position(|(n, _)| n == field)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnumDef {
    pub name: String,
    pub public: bool,
    pub type_params: Vec<String>,
    pub variants: Vec<VariantDef>,
}

impl EnumDef {
    pub fn variant(&self, name: &str) -> Option<&VariantDef> {
        self.variants.iter().find(|v| v.name == name)
    }
    pub fn variant_index(&self, name: &str) -> Option<usize> {
        self.variants.iter().position(|v| v.name == name)
    }
    pub fn max_payload(&self) -> usize {
        self.variants.iter().map(|v| v.fields.len()).max().unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub functions: Vec<Function>,
    pub structs: Vec<StructDef>,
    pub enums: Vec<EnumDef>,
    /// `import "path.uni";` declarations, resolved by the module
    /// loader before checking. Empty in a linked program.
    pub imports: Vec<String>,
}

impl Program {
    pub fn function(&self, name: &str) -> Option<&Function> {
        self.functions.iter().find(|f| f.name == name)
    }
    pub fn struct_def(&self, name: &str) -> Option<&StructDef> {
        self.structs.iter().find(|s| s.name == name)
    }
    pub fn enum_def(&self, name: &str) -> Option<&EnumDef> {
        self.enums.iter().find(|e| e.name == name)
    }
}

/// Escape a string for inclusion inside a double-quoted literal in
/// C / JS / Python / Rust / Uni source.
pub fn escape_string(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Format an f64 so it round-trips and always looks like a float literal.
///
/// This is also the canonical Uni float formatting for `print` and
/// `to_string(float)`: shortest round-trip digits, fixed notation
/// for decimal exponents in [-4, 15] with a trailing `.0` on
/// integers, scientific notation (`1.5e20`, `1e-5`) outside that
/// range, `NaN` / `Infinity` / `-Infinity` spelled out. The C,
/// JavaScript and Python runtimes reimplement exactly this layout
/// (their native `%g` / `String(v)` / `str(v)` all disagree); the
/// Rust back end gets it from `{:?}` directly. x86-64 still uses
/// `%g` and WASM is approximate — see README limitations.
pub fn format_float(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    format!("{:?}", v)
}
