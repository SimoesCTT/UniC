use crate::ast::*;
use crate::error::{CompileError, Result};
use crate::lexer::{lex, Token, TokenKind};

pub fn parse(source: &str) -> Result<Program> {
    let tokens = lex(source)?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &TokenKind {
        &self.tokens[self.pos].kind
    }
    fn peek_token(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn advance(&mut self) -> TokenKind {
        let kind = self.tokens[self.pos].kind.clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        kind
    }
    fn check(&self, kind: &TokenKind) -> bool {
        self.peek() == kind
    }
    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<()> {
        if self.eat(kind) {
            Ok(())
        } else {
            Err(self.error(format!("expected {what}, found {:?}", self.peek())))
        }
    }
    fn error(&self, msg: String) -> CompileError {
        let t = self.peek_token();
        CompileError::at(t.line, t.col, msg)
    }
    fn ident(&mut self, what: &str) -> Result<String> {
        match self.advance() {
            TokenKind::Ident(name) => Ok(name),
            other => Err(self.error(format!("expected {what}, found {other:?}"))),
        }
    }

    fn program(&mut self) -> Result<Program> {
        let mut functions = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut imports = Vec::new();
        while !self.check(&TokenKind::Eof) {
            if self.eat(&TokenKind::Import) {
                match self.advance() {
                    TokenKind::Str(path) => {
                        self.expect(&TokenKind::Semicolon, "`;` after import path")?;
                        imports.push(path);
                    }
                    _ => {
                        return Err(self.error(
                            "expected a string path after `import`, e.g. `import \"math.uni\";`"
                                .to_string(),
                        ))
                    }
                }
                continue;
            }
            let public = self.eat(&TokenKind::Pub);
            if self.check(&TokenKind::Struct) {
                structs.push(self.struct_def(public)?);
            } else if self.check(&TokenKind::Enum) {
                enums.push(self.enum_def(public)?);
            } else {
                functions.push(self.function(public)?);
            }
        }
        if functions.is_empty() && structs.is_empty() && enums.is_empty() && imports.is_empty() {
            return Err(self.error("empty program: expected at least one `fn`".to_string()));
        }
        Ok(Program { functions, structs, enums, imports })
    }

    fn type_params(&mut self) -> Result<Vec<String>> {
        let mut params = Vec::new();
        if self.eat(&TokenKind::Lt) {
            loop {
                let name = self.ident("a type parameter name")?;
                if !name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
                    return Err(self.error(format!(
                        "type parameter `{name}` must start with an uppercase letter"
                    )));
                }
                params.push(name);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::Gt, "`>` after type parameters")?;
        }
        Ok(params)
    }

    fn type_args(&mut self) -> Result<Vec<Type>> {
        let mut args = Vec::new();
        if self.eat(&TokenKind::Lt) {
            loop {
                args.push(self.ty()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::Gt, "`>` after type arguments")?;
        }
        Ok(args)
    }

    fn struct_def(&mut self, public: bool) -> Result<StructDef> {
        self.expect(&TokenKind::Struct, "`struct`")?;
        let name = self.ident("a struct name")?;
        if !name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
            return Err(self.error(format!(
                "struct name `{name}` must start with an uppercase letter"
            )));
        }
        let type_params = self.type_params()?;
        self.expect(&TokenKind::LBrace, "`{` after struct name")?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let field = self.ident("a field name")?;
            self.expect(&TokenKind::Colon, "`:` after field name")?;
            let ty = self.ty()?;
            fields.push((field, ty));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "`}` after struct fields")?;
        if fields.is_empty() {
            return Err(self.error(format!("struct `{name}` must have at least one field")));
        }
        Ok(StructDef { name, public, type_params, fields })
    }

    fn enum_def(&mut self, public: bool) -> Result<EnumDef> {
        self.expect(&TokenKind::Enum, "`enum`")?;
        let name = self.ident("an enum name")?;
        if !name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
            return Err(self.error(format!(
                "enum name `{name}` must start with an uppercase letter"
            )));
        }
        let type_params = self.type_params()?;
        self.expect(&TokenKind::LBrace, "`{` after enum name")?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let variant = self.ident("a variant name")?;
            if !variant.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false) {
                return Err(self.error(format!(
                    "variant name `{variant}` must start with an uppercase letter"
                )));
            }
            let mut fields = Vec::new();
            if self.eat(&TokenKind::LParen) {
                if !self.check(&TokenKind::RParen) {
                    loop {
                        fields.push(self.ty()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RParen, "`)` after variant fields")?;
            }
            variants.push(VariantDef { name: variant, fields });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "`}` after enum variants")?;
        if variants.is_empty() {
            return Err(self.error(format!("enum `{name}` must have at least one variant")));
        }
        Ok(EnumDef { name, public, type_params, variants })
    }

    fn pattern(&mut self) -> Result<Pattern> {
        let name = self.ident("a pattern (`Enum::Variant(bindings)` or `_`)")?;
        if name == "_" {
            return Ok(Pattern::Wildcard);
        }
        self.expect(&TokenKind::ColonColon, "`::` in pattern")?;
        let second = self.ident("a variant name in pattern")?;
        // `module::Enum::Variant(...)` or `Enum::Variant(...)`
        let (name, variant) = if self.eat(&TokenKind::ColonColon) {
            let variant = self.ident("a variant name in pattern")?;
            (format!("{name}::{second}"), variant)
        } else {
            (name, second)
        };
        let mut bindings = Vec::new();
        if self.eat(&TokenKind::LParen) {
            if !self.check(&TokenKind::RParen) {
                loop {
                    bindings.push(self.ident("a binding name in pattern")?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RParen, "`)` after pattern bindings")?;
        }
        Ok(Pattern::Variant { enum_name: name, variant, bindings })
    }

    /// Statement match: arms are blocks.
    /// `match shape { Shape::Circle(r) => { print(r); } _ => { } }`
    fn match_stmt(&mut self) -> Result<Stmt> {
        self.expect(&TokenKind::Match, "`match`")?;
        let scrutinee = self.expression()?;
        self.expect(&TokenKind::LBrace, "`{` after match scrutinee")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let pattern = self.pattern()?;
            self.expect(&TokenKind::FatArrow, "`=>` after match pattern")?;
            let body = self.block()?;
            arms.push(MatchArm { pattern, body });
            self.eat(&TokenKind::Comma);
        }
        self.expect(&TokenKind::RBrace, "`}` after match arms")?;
        if arms.is_empty() {
            return Err(self.error("match must have at least one arm".to_string()));
        }
        Ok(Stmt::Match { scrutinee, arms })
    }

    /// Expression match: arms are expressions.
    /// `let area = match shape { Shape::Circle(r) => 3.14 * r * r, _ => 0.0 };`
    fn match_expr(&mut self) -> Result<Expr> {
        // `match` token already consumed by primary_atom.
        let scrutinee = self.expression()?;
        self.expect(&TokenKind::LBrace, "`{` after match scrutinee")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let pattern = self.pattern()?;
            self.expect(&TokenKind::FatArrow, "`=>` after match pattern")?;
            let expr = self.expression()?;
            arms.push(MatchExprArm { pattern, expr });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "`}` after match arms")?;
        if arms.is_empty() {
            return Err(self.error("match must have at least one arm".to_string()));
        }
        Ok(Expr::Match { scrutinee: Box::new(scrutinee), arms })
    }

    fn ty(&mut self) -> Result<Type> {
        // Parenthesized type: `(fn(int) -> int)[]`
        if self.eat(&TokenKind::LParen) {
            let mut ty = self.ty()?;
            self.expect(&TokenKind::RParen, "`)` in parenthesized type")?;
            while self.eat(&TokenKind::LBracket) {
                self.expect(&TokenKind::RBracket, "`]` in array type")?;
                ty = Type::Array(Box::new(ty));
            }
            return Ok(ty);
        }
        // Function type: `fn(int, string) -> bool`
        if self.eat(&TokenKind::Fn) {
            self.expect(&TokenKind::LParen, "`(` after `fn` in function type")?;
            let mut params = Vec::new();
            if !self.check(&TokenKind::RParen) {
                loop {
                    params.push(self.ty()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RParen, "`)` in function type")?;
            let ret = if self.eat(&TokenKind::Arrow) {
                self.ty()?
            } else {
                Type::Void
            };
            let mut ty = Type::Func(params, Box::new(ret));
            while self.eat(&TokenKind::LBracket) {
                self.expect(&TokenKind::RBracket, "`]` in array type")?;
                ty = Type::Array(Box::new(ty));
            }
            return Ok(ty);
        }
        let name = self.ident("a type name (int, float, bool, string, void, or a type name)")?;
        // Qualified type from an imported module: `geometry::Point`.
        let name = if self.eat(&TokenKind::ColonColon) {
            let type_name = self.ident("a type name after `::`")?;
            format!("{name}::{type_name}")
        } else {
            name
        };
        let type_args = self.type_args()?;
        let mut ty = match Type::from_name(&name) {
            Some(ty) if type_args.is_empty() => ty,
            _ => Type::Struct(name, type_args),
        };
        while self.eat(&TokenKind::LBracket) {
            self.expect(&TokenKind::RBracket, "`]` in array type")?;
            ty = Type::Array(Box::new(ty));
        }
        Ok(ty)
    }

    fn function(&mut self, public: bool) -> Result<Function> {
        self.expect(&TokenKind::Fn, "`fn`")?;
        let name = self.ident("a function name")?;
        let type_params = self.type_params()?;
        self.expect(&TokenKind::LParen, "`(` after function name")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let pname = self.ident("a parameter name")?;
                self.expect(&TokenKind::Colon, "`:` after parameter name")?;
                let pty = self.ty()?;
                if pty == Type::Void {
                    return Err(self.error(format!("parameter `{pname}` cannot have type void")));
                }
                params.push((pname, pty));
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "`)` after parameters")?;
        let return_type = if self.eat(&TokenKind::Arrow) {
            self.ty()?
        } else {
            Type::Void
        };
        let body = self.block()?;
        Ok(Function { name, public, type_params, params, return_type, body })
    }

    fn block(&mut self) -> Result<Vec<Stmt>> {
        self.expect(&TokenKind::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            if self.check(&TokenKind::Eof) {
                return Err(self.error("unexpected end of file inside block, expected `}`".to_string()));
            }
            stmts.push(self.statement()?);
        }
        self.expect(&TokenKind::RBrace, "`}`")?;
        Ok(stmts)
    }

    fn statement(&mut self) -> Result<Stmt> {
        match self.peek().clone() {
            TokenKind::Let => {
                self.advance();
                let mutable = self.eat(&TokenKind::Mut);
                let name = self.ident("a variable name after `let`")?;
                let ty = if self.eat(&TokenKind::Colon) {
                    Some(self.ty()?)
                } else {
                    None
                };
                self.expect(&TokenKind::Assign, "`=` in let statement")?;
                let init = self.expression()?;
                self.expect(&TokenKind::Semicolon, "`;` after let statement")?;
                Ok(Stmt::Let { name, mutable, ty, init })
            }
            TokenKind::Print => {
                self.advance();
                self.expect(&TokenKind::LParen, "`(` after print")?;
                let expr = self.expression()?;
                self.expect(&TokenKind::RParen, "`)` after print argument")?;
                self.expect(&TokenKind::Semicolon, "`;` after print statement")?;
                Ok(Stmt::Print(expr))
            }
            TokenKind::Return => {
                self.advance();
                if self.eat(&TokenKind::Semicolon) {
                    Ok(Stmt::Return(None))
                } else {
                    let expr = self.expression()?;
                    self.expect(&TokenKind::Semicolon, "`;` after return")?;
                    Ok(Stmt::Return(Some(expr)))
                }
            }
            TokenKind::If => {
                self.advance();
                let cond = self.expression()?;
                let then_block = self.block()?;
                let else_block = if self.eat(&TokenKind::Else) {
                    if self.check(&TokenKind::If) {
                        // else if: desugar to a nested if in the else block
                        Some(vec![self.statement()?])
                    } else {
                        Some(self.block()?)
                    }
                } else {
                    None
                };
                Ok(Stmt::If { cond, then_block, else_block })
            }
            TokenKind::While => {
                self.advance();
                let cond = self.expression()?;
                let body = self.block()?;
                Ok(Stmt::While { cond, body })
            }
            TokenKind::Match => self.match_stmt(),
            TokenKind::For => {
                self.advance();
                let var = self.ident("a loop variable after `for`")?;
                self.expect(&TokenKind::In, "`in` in for loop")?;
                let first = self.expression()?;
                if self.eat(&TokenKind::DotDot) {
                    let end = self.expression()?;
                    let body = self.block()?;
                    Ok(Stmt::For { var, start: first, end, body })
                } else {
                    let body = self.block()?;
                    Ok(Stmt::ForEach { var, iterable: first, body })
                }
            }
            TokenKind::Break => {
                self.advance();
                self.expect(&TokenKind::Semicolon, "`;` after break")?;
                Ok(Stmt::Break)
            }
            TokenKind::Continue => {
                self.advance();
                self.expect(&TokenKind::Semicolon, "`;` after continue")?;
                Ok(Stmt::Continue)
            }
            TokenKind::LBrace => Ok(Stmt::Block(self.block()?)),
            _ => {
                let expr = self.expression()?;
                if self.eat(&TokenKind::Assign) {
                    let value = self.expression()?;
                    self.expect(&TokenKind::Semicolon, "`;` after assignment")?;
                    match expr {
                        Expr::Var(name) => Ok(Stmt::Assign { name, expr: value }),
                        Expr::Index { target, index } => Ok(Stmt::IndexAssign {
                            target: *target,
                            index: *index,
                            expr: value,
                        }),
                        Expr::Field { target, field } => Ok(Stmt::FieldAssign {
                            target: *target,
                            field,
                            expr: value,
                        }),
                        _ => Err(self.error(
                            "invalid assignment target (expected a variable, index or field)"
                                .to_string(),
                        )),
                    }
                } else {
                    self.expect(&TokenKind::Semicolon, "`;` after expression statement")?;
                    Ok(Stmt::Expr(expr))
                }
            }
        }
    }

    // Expression grammar, lowest to highest precedence:
    //   or -> and -> equality -> comparison -> term -> factor -> unary -> call/primary
    fn expression(&mut self) -> Result<Expr> {
        self.or_expr()
    }
    fn or_expr(&mut self) -> Result<Expr> {
        let mut expr = self.and_expr()?;
        while self.eat(&TokenKind::OrOr) {
            let right = self.and_expr()?;
            expr = Expr::Binary { op: BinOp::Or, left: Box::new(expr), right: Box::new(right) };
        }
        Ok(expr)
    }
    fn and_expr(&mut self) -> Result<Expr> {
        let mut expr = self.equality()?;
        while self.eat(&TokenKind::AndAnd) {
            let right = self.equality()?;
            expr = Expr::Binary { op: BinOp::And, left: Box::new(expr), right: Box::new(right) };
        }
        Ok(expr)
    }
    fn equality(&mut self) -> Result<Expr> {
        let mut expr = self.comparison()?;
        loop {
            let op = if self.eat(&TokenKind::EqEq) {
                BinOp::Eq
            } else if self.eat(&TokenKind::NotEq) {
                BinOp::Ne
            } else {
                break;
            };
            let right = self.comparison()?;
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right) };
        }
        Ok(expr)
    }
    fn comparison(&mut self) -> Result<Expr> {
        let mut expr = self.term()?;
        loop {
            let op = if self.eat(&TokenKind::Lt) {
                BinOp::Lt
            } else if self.eat(&TokenKind::Le) {
                BinOp::Le
            } else if self.eat(&TokenKind::Gt) {
                BinOp::Gt
            } else if self.eat(&TokenKind::Ge) {
                BinOp::Ge
            } else {
                break;
            };
            let right = self.term()?;
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right) };
        }
        Ok(expr)
    }
    fn term(&mut self) -> Result<Expr> {
        let mut expr = self.factor()?;
        loop {
            let op = if self.eat(&TokenKind::Plus) {
                BinOp::Add
            } else if self.eat(&TokenKind::Minus) {
                BinOp::Sub
            } else {
                break;
            };
            let right = self.factor()?;
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right) };
        }
        Ok(expr)
    }
    fn factor(&mut self) -> Result<Expr> {
        let mut expr = self.unary()?;
        loop {
            let op = if self.eat(&TokenKind::Star) {
                BinOp::Mul
            } else if self.eat(&TokenKind::Slash) {
                BinOp::Div
            } else if self.eat(&TokenKind::Percent) {
                BinOp::Mod
            } else {
                break;
            };
            let right = self.unary()?;
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right) };
        }
        Ok(expr)
    }
    fn unary(&mut self) -> Result<Expr> {
        if self.eat(&TokenKind::Minus) {
            // Fold -<int literal> here so i64::MIN-adjacent literals parse sanely.
            let expr = self.unary()?;
            return Ok(Expr::Unary { op: UnOp::Neg, expr: Box::new(expr) });
        }
        if self.eat(&TokenKind::Bang) {
            let expr = self.unary()?;
            return Ok(Expr::Unary { op: UnOp::Not, expr: Box::new(expr) });
        }
        self.primary()
    }
    fn primary(&mut self) -> Result<Expr> {
        let mut expr = self.primary_atom()?;
        loop {
            if self.eat(&TokenKind::LBracket) {
                let index = self.expression()?;
                self.expect(&TokenKind::RBracket, "`]` after index")?;
                expr = Expr::Index { target: Box::new(expr), index: Box::new(index) };
            } else if self.eat(&TokenKind::Dot) {
                let field = self.ident("a field name after `.`")?;
                expr = Expr::Field { target: Box::new(expr), field };
            } else if self.check(&TokenKind::LParen)
                && !matches!(expr, Expr::StructLit { .. } | Expr::EnumLit { .. })
            {
                self.advance();
                let mut args = Vec::new();
                if !self.check(&TokenKind::RParen) {
                    loop {
                        args.push(self.expression()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RParen, "`)` after call arguments")?;
                expr = Expr::CallExpr { callee: Box::new(expr), args };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    /// Arguments after an already-consumed `(`.
    fn call_args(&mut self) -> Result<Vec<Expr>> {
        let mut args = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                args.push(self.expression()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "`)` after call arguments")?;
        Ok(args)
    }

    fn variant_args(&mut self) -> Result<Vec<Expr>> {
        if self.eat(&TokenKind::LParen) {
            self.call_args()
        } else {
            Ok(Vec::new())
        }
    }

    /// Fields after an already-consumed `{`.
    fn struct_fields(&mut self) -> Result<Vec<(String, Expr)>> {
        let mut fields = Vec::new();
        if !self.check(&TokenKind::RBrace) {
            loop {
                let field = self.ident("a field name in struct literal")?;
                self.expect(&TokenKind::Colon, "`:` after field name")?;
                let value = self.expression()?;
                fields.push((field, value));
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.check(&TokenKind::RBrace) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RBrace, "`}` after struct literal")?;
        Ok(fields)
    }

    fn primary_atom(&mut self) -> Result<Expr> {
        let tok = self.peek_token().clone();
        match self.advance() {
            TokenKind::Int(v) => Ok(Expr::Int(v)),
            TokenKind::Float(v) => Ok(Expr::Float(v)),
            TokenKind::Str(s) => Ok(Expr::Str(s)),
            TokenKind::True => Ok(Expr::Bool(true)),
            TokenKind::False => Ok(Expr::Bool(false)),
            TokenKind::LParen => {
                let expr = self.expression()?;
                self.expect(&TokenKind::RParen, "`)` after expression")?;
                Ok(expr)
            }
            TokenKind::LBracket => {
                let mut elems = Vec::new();
                if !self.check(&TokenKind::RBracket) {
                    loop {
                        elems.push(self.expression()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                        if self.check(&TokenKind::RBracket) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RBracket, "`]` after array literal")?;
                Ok(Expr::ArrayLit { elems, elem_type: None })
            }
            TokenKind::Match => self.match_expr(),
            TokenKind::Fn => {
                self.expect(&TokenKind::LParen, "`(` after `fn` in closure")?;
                let mut params = Vec::new();
                if !self.check(&TokenKind::RParen) {
                    loop {
                        let pname = self.ident("a parameter name")?;
                        self.expect(&TokenKind::Colon, "`:` after parameter name")?;
                        let pty = self.ty()?;
                        params.push((pname, pty));
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RParen, "`)` after closure parameters")?;
                let return_type = if self.eat(&TokenKind::Arrow) {
                    self.ty()?
                } else {
                    Type::Void
                };
                let body = if self.eat(&TokenKind::FatArrow) {
                    let expr = self.expression()?;
                    if return_type == Type::Void {
                        vec![Stmt::Expr(expr)]
                    } else {
                        vec![Stmt::Return(Some(expr))]
                    }
                } else {
                    self.block()?
                };
                Ok(Expr::Lambda { params, return_type, body })
            }
            TokenKind::Ident(name) => {
                let is_type_name =
                    name.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false);
                // Turbofish: `id::<int>(x)`
                if self.check(&TokenKind::ColonColon)
                    && self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(&TokenKind::Lt)
                {
                    self.advance();
                    let type_args = self.type_args()?;
                    self.expect(&TokenKind::LParen, "`(` after turbofish type arguments")?;
                    let args = self.call_args()?;
                    return Ok(Expr::Call { name, type_args, args });
                }
                // Generic type literal: `Pair<int, string> { ... }`,
                // `Option<int>::Some(1)`
                if is_type_name && self.check(&TokenKind::Lt) {
                    let type_args = self.type_args()?;
                    if self.eat(&TokenKind::ColonColon) {
                        let variant = self.ident("a variant name after `::`")?;
                        let args = self.variant_args()?;
                        return Ok(Expr::EnumLit { enum_name: name, type_args, variant, args });
                    }
                    self.expect(&TokenKind::LBrace, "`{` after generic struct name")?;
                    let fields = self.struct_fields()?;
                    return Ok(Expr::StructLit { name, type_args, fields });
                }
                if self.check(&TokenKind::ColonColon) {
                    self.advance();
                    let second = self.ident("a name after `::`")?;
                    let second_is_type = second
                        .chars()
                        .next()
                        .map(|c| c.is_ascii_uppercase())
                        .unwrap_or(false);
                    if !second_is_type {
                        // module::function(args) or module::function::<T>(args)
                        let type_args = if self.check(&TokenKind::ColonColon)
                            && self.tokens.get(self.pos + 1).map(|t| &t.kind)
                                == Some(&TokenKind::Lt)
                        {
                            self.advance();
                            self.type_args()?
                        } else {
                            Vec::new()
                        };
                        if type_args.is_empty() && !self.check(&TokenKind::LParen) {
                            // Function as a value: `math::square`
                            return Ok(Expr::Var(format!("{name}::{second}")));
                        }
                        self.expect(&TokenKind::LParen, "`(` after qualified function name")?;
                        let args = self.call_args()?;
                        return Ok(Expr::Call {
                            name: format!("{name}::{second}"),
                            type_args,
                            args,
                        });
                    }
                    let type_args = self.type_args()?;
                    if self.eat(&TokenKind::ColonColon) {
                        // module::Enum::Variant(args)
                        let variant = self.ident("a variant name after `::`")?;
                        let args = self.variant_args()?;
                        return Ok(Expr::EnumLit {
                            enum_name: format!("{name}::{second}"),
                            type_args,
                            variant,
                            args,
                        });
                    }
                    if self.check(&TokenKind::LBrace) {
                        // module::Struct { fields }
                        self.advance();
                        let fields = self.struct_fields()?;
                        return Ok(Expr::StructLit {
                            name: format!("{name}::{second}"),
                            type_args,
                            fields,
                        });
                    }
                    // Enum::Variant(args) in the same module
                    let args = self.variant_args()?;
                    return Ok(Expr::EnumLit {
                        enum_name: name,
                        type_args,
                        variant: second,
                        args,
                    });
                }
                if self.check(&TokenKind::LParen) {
                    self.advance();
                    let args = self.call_args()?;
                    Ok(Expr::Call { name, type_args: Vec::new(), args })
                } else if is_type_name && self.check(&TokenKind::LBrace) {
                    self.advance();
                    let fields = self.struct_fields()?;
                    Ok(Expr::StructLit { name, type_args: Vec::new(), fields })
                } else {
                    Ok(Expr::Var(name))
                }
            }
            other => Err(CompileError::at(
                tok.line,
                tok.col,
                format!("expected an expression, found {other:?}"),
            )),
        }
    }
}

/// Pretty-print a program back to Uni source (used by `unic ast` as a
/// readable tree dump and handy for debugging the optimizer).
pub fn print_program(program: &Program) -> String {
    let mut out = String::new();
    for import in &program.imports {
        out.push_str(&format!("import \"{import}\";\n"));
    }
    if !program.imports.is_empty() {
        out.push('\n');
    }
    for st in &program.structs {
        let fields: Vec<String> = st.fields.iter().map(|(n, t)| format!("{n}: {t}")).collect();
        let tp = if st.type_params.is_empty() { String::new() } else { format!("<{}>", st.type_params.join(", ")) };
        out.push_str(&format!("struct {}{tp} {{ {} }}\n\n", st.name, fields.join(", ")));
    }
    for en in &program.enums {
        let variants: Vec<String> = en
            .variants
            .iter()
            .map(|v| {
                if v.fields.is_empty() {
                    v.name.clone()
                } else {
                    let fields: Vec<String> =
                        v.fields.iter().map(|t| t.name()).collect();
                    format!("{}({})", v.name, fields.join(", "))
                }
            })
            .collect();
        let tp = if en.type_params.is_empty() { String::new() } else { format!("<{}>", en.type_params.join(", ")) };
        out.push_str(&format!("enum {}{tp} {{ {} }}\n\n", en.name, variants.join(", ")));
    }
    for f in &program.functions {
        let params: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
        let tp = if f.type_params.is_empty() { String::new() } else { format!("<{}>", f.type_params.join(", ")) };
        out.push_str(&format!("fn {}{tp}({}) -> {} {{\n", f.name, params.join(", "), f.return_type));
        for stmt in &f.body {
            print_stmt(stmt, 1, &mut out);
        }
        out.push_str("}\n\n");
    }
    out
}

fn indent(level: usize) -> String {
    "    ".repeat(level)
}

fn print_stmt(stmt: &Stmt, level: usize, out: &mut String) {
    let pad = indent(level);
    match stmt {
        Stmt::Let { name, mutable, ty, init } => {
            let m = if *mutable { "mut " } else { "" };
            let t = ty.as_ref().map(|t| format!(": {t}")).unwrap_or_default();
            out.push_str(&format!("{pad}let {m}{name}{t} = {};\n", print_expr(init)));
        }
        Stmt::Assign { name, expr } => {
            out.push_str(&format!("{pad}{name} = {};\n", print_expr(expr)));
        }
        Stmt::IndexAssign { target, index, expr } => {
            out.push_str(&format!(
                "{pad}{}[{}] = {};\n",
                print_expr(target),
                print_expr(index),
                print_expr(expr)
            ));
        }
        Stmt::FieldAssign { target, field, expr } => {
            out.push_str(&format!(
                "{pad}{}.{field} = {};\n",
                print_expr(target),
                print_expr(expr)
            ));
        }
        Stmt::Print(expr) => out.push_str(&format!("{pad}print({});\n", print_expr(expr))),
        Stmt::Return(Some(expr)) => {
            out.push_str(&format!("{pad}return {};\n", print_expr(expr)))
        }
        Stmt::Return(None) => out.push_str(&format!("{pad}return;\n")),
        Stmt::If { cond, then_block, else_block } => {
            out.push_str(&format!("{pad}if {} {{\n", print_expr(cond)));
            for s in then_block {
                print_stmt(s, level + 1, out);
            }
            if let Some(else_block) = else_block {
                out.push_str(&format!("{pad}}} else {{\n"));
                for s in else_block {
                    print_stmt(s, level + 1, out);
                }
            }
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::While { cond, body } => {
            out.push_str(&format!("{pad}while {} {{\n", print_expr(cond)));
            for s in body {
                print_stmt(s, level + 1, out);
            }
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::For { var, start, end, body } => {
            out.push_str(&format!(
                "{pad}for {var} in {}..{} {{\n",
                print_expr(start),
                print_expr(end)
            ));
            for s in body {
                print_stmt(s, level + 1, out);
            }
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::ForEach { var, iterable, body } => {
            out.push_str(&format!("{pad}for {var} in {} {{\n", print_expr(iterable)));
            for s in body {
                print_stmt(s, level + 1, out);
            }
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::Match { scrutinee, arms } => {
            out.push_str(&format!("{pad}match {} {{\n", print_expr(scrutinee)));
            for arm in arms {
                out.push_str(&format!("{pad}    {} => {{\n", print_pattern(&arm.pattern)));
                for s in &arm.body {
                    print_stmt(s, level + 2, out);
                }
                out.push_str(&format!("{pad}    }}\n"));
            }
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::Break => out.push_str(&format!("{pad}break;\n")),
        Stmt::Continue => out.push_str(&format!("{pad}continue;\n")),
        Stmt::Expr(expr) => out.push_str(&format!("{pad}{};\n", print_expr(expr))),
        Stmt::Block(stmts) => {
            out.push_str(&format!("{pad}{{\n"));
            for s in stmts {
                print_stmt(s, level + 1, out);
            }
            out.push_str(&format!("{pad}}}\n"));
        }
    }
}

pub fn print_expr(expr: &Expr) -> String {
    match expr {
        Expr::Int(v) => v.to_string(),
        Expr::Float(v) => format_float(*v),
        Expr::Bool(v) => v.to_string(),
        Expr::Str(s) => format!("\"{}\"", escape_string(s)),
        Expr::Var(name) => name.clone(),
        Expr::Unary { op, expr } => {
            let sym = match op {
                UnOp::Neg => "-",
                UnOp::Not => "!",
            };
            format!("({sym}{})", print_expr(expr))
        }
        Expr::Binary { op, left, right } => {
            format!("({} {} {})", print_expr(left), op.symbol(), print_expr(right))
        }
        Expr::Call { name, type_args, args } => {
            let args: Vec<String> = args.iter().map(print_expr).collect();
            if type_args.is_empty() {
                format!("{name}({})", args.join(", "))
            } else {
                let ta: Vec<String> = type_args.iter().map(|t| t.name()).collect();
                format!("{name}::<{}>({})", ta.join(", "), args.join(", "))
            }
        }
        Expr::CallExpr { callee, args } => {
            let args: Vec<String> = args.iter().map(print_expr).collect();
            format!("{}({})", print_expr(callee), args.join(", "))
        }
        Expr::Lambda { params, return_type, body } => {
            let params: Vec<String> =
                params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
            let mut inner = String::new();
            for stmt in body {
                print_stmt(stmt, 1, &mut inner);
            }
            format!("fn({}) -> {return_type} {{\n{inner}}}", params.join(", "))
        }
        Expr::ArrayLit { elems, .. } => {
            let elems: Vec<String> = elems.iter().map(print_expr).collect();
            format!("[{}]", elems.join(", "))
        }
        Expr::Index { target, index } => {
            format!("{}[{}]", print_expr(target), print_expr(index))
        }
        Expr::Field { target, field } => format!("{}.{field}", print_expr(target)),
        Expr::EnumLit { enum_name, variant, args, .. } => {
            if args.is_empty() {
                format!("{enum_name}::{variant}")
            } else {
                let args: Vec<String> = args.iter().map(print_expr).collect();
                format!("{enum_name}::{variant}({})", args.join(", "))
            }
        }
        Expr::Match { scrutinee, arms } => {
            let arms: Vec<String> = arms
                .iter()
                .map(|arm| format!("{} => {}", print_pattern(&arm.pattern), print_expr(&arm.expr)))
                .collect();
            format!("match {} {{ {} }}", print_expr(scrutinee), arms.join(", "))
        }
        Expr::StructLit { name, fields, .. } => {
            let fields: Vec<String> =
                fields.iter().map(|(n, e)| format!("{n}: {}", print_expr(e))).collect();
            format!("{name} {{ {} }}", fields.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_precedence() {
        let prog = parse("fn main() -> int { return 1 + 2 * 3; }").unwrap();
        // 1 + (2*3), not (1+2)*3
        let text = print_program(&prog);
        assert!(text.contains("(1 + (2 * 3))"), "{text}");
    }

    #[test]
    fn parses_else_if() {
        let prog = parse(
            "fn main() -> int { if false { return 1; } else if true { return 2; } else { return 3; } }",
        )
        .unwrap();
        assert_eq!(prog.functions.len(), 1);
    }
}


fn print_pattern(pattern: &Pattern) -> String {
    match pattern {
        Pattern::Wildcard => "_".to_string(),
        Pattern::Variant { enum_name, variant, bindings } => {
            if bindings.is_empty() {
                format!("{enum_name}::{variant}")
            } else {
                format!("{enum_name}::{variant}({})", bindings.join(", "))
            }
        }
    }
}
