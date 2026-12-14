use crate::ast::*;

/// AST optimizer: constant folding, algebraic identities (pure operands
/// only, so calls are never dropped), boolean simplification and dead
/// branch / dead loop elimination. Runs after type checking, so every
/// rewrite is type-preserving.
pub fn optimize(program: &Program) -> Program {
    Program {
        structs: program.structs.clone(),
        enums: program.enums.clone(),
        imports: program.imports.clone(),
        functions: program
            .functions
            .iter()
            .map(|f| Function {
                name: f.name.clone(),
                public: f.public,
                type_params: f.type_params.clone(),
                params: f.params.clone(),
                return_type: f.return_type.clone(),
                body: optimize_block(&f.body),
            })
            .collect(),
    }
}

fn optimize_block(stmts: &[Stmt]) -> Vec<Stmt> {
    let mut out = Vec::new();
    for stmt in stmts {
        match optimize_stmt(stmt) {
            Some(stmt) => {
                let is_return = matches!(stmt, Stmt::Return(_));
                out.push(stmt);
                if is_return {
                    // Everything after a return in this block is dead.
                    break;
                }
            }
            None => {}
        }
    }
    out
}

fn optimize_stmt(stmt: &Stmt) -> Option<Stmt> {
    match stmt {
        Stmt::Let { name, mutable, ty, init } => Some(Stmt::Let {
            name: name.clone(),
            mutable: *mutable,
            ty: ty.clone(),
            init: optimize_expr(init),
        }),
        Stmt::Assign { name, expr } => Some(Stmt::Assign {
            name: name.clone(),
            expr: optimize_expr(expr),
        }),
        Stmt::IndexAssign { target, index, expr } => Some(Stmt::IndexAssign {
            target: optimize_expr(target),
            index: optimize_expr(index),
            expr: optimize_expr(expr),
        }),
        Stmt::FieldAssign { target, field, expr } => Some(Stmt::FieldAssign {
            target: optimize_expr(target),
            field: field.clone(),
            expr: optimize_expr(expr),
        }),
        Stmt::Print(expr) => Some(Stmt::Print(optimize_expr(expr))),
        Stmt::Return(expr) => Some(Stmt::Return(expr.as_ref().map(optimize_expr))),
        Stmt::If { cond, then_block, else_block } => {
            let cond = optimize_expr(cond);
            match cond {
                Expr::Bool(true) => Some(Stmt::Block(optimize_block(then_block))),
                Expr::Bool(false) => else_block
                    .as_ref()
                    .map(|b| Stmt::Block(optimize_block(b))),
                cond => Some(Stmt::If {
                    cond,
                    then_block: optimize_block(then_block),
                    else_block: else_block.as_ref().map(|b| optimize_block(b)),
                }),
            }
        }
        Stmt::While { cond, body } => {
            let cond = optimize_expr(cond);
            if cond == Expr::Bool(false) {
                None
            } else {
                Some(Stmt::While { cond, body: optimize_block(body) })
            }
        }
        Stmt::For { var, start, end, body } => Some(Stmt::For {
            var: var.clone(),
            start: optimize_expr(start),
            end: optimize_expr(end),
            body: optimize_block(body),
        }),
        Stmt::ForEach { var, iterable, body } => Some(Stmt::ForEach {
            var: var.clone(),
            iterable: optimize_expr(iterable),
            body: optimize_block(body),
        }),
        Stmt::Match { scrutinee, arms } => Some(Stmt::Match {
            scrutinee: optimize_expr(scrutinee),
            arms: arms
                .iter()
                .map(|arm| MatchArm {
                    pattern: arm.pattern.clone(),
                    body: optimize_block(&arm.body),
                })
                .collect(),
        }),
        Stmt::Break => Some(Stmt::Break),
        Stmt::Continue => Some(Stmt::Continue),
        Stmt::Expr(expr) => Some(Stmt::Expr(optimize_expr(expr))),
        Stmt::Block(stmts) => Some(Stmt::Block(optimize_block(stmts))),
    }
}

pub fn optimize_expr(expr: &Expr) -> Expr {
    match expr {
        Expr::Unary { op, expr } => {
            let inner = optimize_expr(expr);
            match (op, &inner) {
                (UnOp::Neg, Expr::Int(v)) => Expr::Int(v.wrapping_neg()),
                (UnOp::Neg, Expr::Float(v)) => Expr::Float(-v),
                (UnOp::Not, Expr::Bool(v)) => Expr::Bool(!v),
                (UnOp::Neg, Expr::Unary { op: UnOp::Neg, expr }) => (**expr).clone(),
                (UnOp::Not, Expr::Unary { op: UnOp::Not, expr }) => (**expr).clone(),
                _ => Expr::Unary { op: *op, expr: Box::new(inner) },
            }
        }
        Expr::Binary { op, left, right } => {
            let left = optimize_expr(left);
            let right = optimize_expr(right);
            fold_binary(*op, left, right)
        }
        Expr::Call { name, type_args, args } => Expr::Call {
            name: name.clone(),
            type_args: type_args.clone(),
            args: args.iter().map(optimize_expr).collect(),
        },
        Expr::ArrayLit { elems, elem_type } => Expr::ArrayLit {
            elems: elems.iter().map(optimize_expr).collect(),
            elem_type: elem_type.clone(),
        },
        Expr::Index { target, index } => Expr::Index {
            target: Box::new(optimize_expr(target)),
            index: Box::new(optimize_expr(index)),
        },
        Expr::Field { target, field } => Expr::Field {
            target: Box::new(optimize_expr(target)),
            field: field.clone(),
        },
        Expr::EnumLit { enum_name, type_args, variant, args } => Expr::EnumLit {
            enum_name: enum_name.clone(),
            type_args: type_args.clone(),
            variant: variant.clone(),
            args: args.iter().map(optimize_expr).collect(),
        },
        Expr::Match { scrutinee, arms } => Expr::Match {
            scrutinee: Box::new(optimize_expr(scrutinee)),
            arms: arms
                .iter()
                .map(|arm| MatchExprArm {
                    pattern: arm.pattern.clone(),
                    expr: optimize_expr(&arm.expr),
                })
                .collect(),
        },
        Expr::StructLit { name, type_args, fields } => Expr::StructLit {
            name: name.clone(),
            type_args: type_args.clone(),
            fields: fields
                .iter()
                .map(|(n, e)| (n.clone(), optimize_expr(e)))
                .collect(),
        },
        Expr::CallExpr { callee, args } => Expr::CallExpr {
            callee: Box::new(optimize_expr(callee)),
            args: args.iter().map(optimize_expr).collect(),
        },
        Expr::Lambda { params, return_type, body } => Expr::Lambda {
            params: params.clone(),
            return_type: return_type.clone(),
            body: optimize_block(body),
        },
        other => other.clone(),
    }
}

fn fold_binary(op: BinOp, left: Expr, right: Expr) -> Expr {
    // Short-circuit identities. The dropped side must be pure, otherwise
    // a call in it would silently disappear.
    match op {
        BinOp::And => {
            if left == Expr::Bool(false) && right.is_pure() {
                return Expr::Bool(false);
            }
            if left == Expr::Bool(true) {
                return right;
            }
            if right == Expr::Bool(true) && left.is_pure() {
                return left;
            }
        }
        BinOp::Or => {
            if left == Expr::Bool(true) && right.is_pure() {
                return Expr::Bool(true);
            }
            if left == Expr::Bool(false) {
                return right;
            }
            if right == Expr::Bool(false) && left.is_pure() {
                return left;
            }
        }
        _ => {}
    }
    // Algebraic identities.
    match op {
        BinOp::Add if right == Expr::Int(0) => return left,
        BinOp::Add if left == Expr::Int(0) => return right,
        BinOp::Sub if right == Expr::Int(0) => return left,
        BinOp::Mul if right == Expr::Int(1) => return left,
        BinOp::Mul if left == Expr::Int(1) => return right,
        BinOp::Mul if (right == Expr::Int(0) || left == Expr::Int(0))
            && left.is_pure()
            && right.is_pure() =>
        {
            return Expr::Int(0)
        }
        BinOp::Div if right == Expr::Int(1) => return left,
        _ => {}
    }
    // Constant folding.
    match (&left, &right) {
        (Expr::Int(a), Expr::Int(b)) => {
            let (a, b) = (*a, *b);
            let folded = match op {
                BinOp::Add => Some(Expr::Int(a.wrapping_add(b))),
                BinOp::Sub => Some(Expr::Int(a.wrapping_sub(b))),
                BinOp::Mul => Some(Expr::Int(a.wrapping_mul(b))),
                // Do not fold division/modulo by zero: it is a runtime
                // error on every target and must stay one.
                BinOp::Div if b != 0 => Some(Expr::Int(a.wrapping_div(b))),
                BinOp::Mod if b != 0 => Some(Expr::Int(a.wrapping_rem(b))),
                BinOp::Eq => Some(Expr::Bool(a == b)),
                BinOp::Ne => Some(Expr::Bool(a != b)),
                BinOp::Lt => Some(Expr::Bool(a < b)),
                BinOp::Le => Some(Expr::Bool(a <= b)),
                BinOp::Gt => Some(Expr::Bool(a > b)),
                BinOp::Ge => Some(Expr::Bool(a >= b)),
                _ => None,
            };
            if let Some(expr) = folded {
                return expr;
            }
        }
        (Expr::Float(a), Expr::Float(b)) => {
            let (a, b) = (*a, *b);
            let folded = match op {
                BinOp::Add => Some(Expr::Float(a + b)),
                BinOp::Sub => Some(Expr::Float(a - b)),
                BinOp::Mul => Some(Expr::Float(a * b)),
                BinOp::Div => Some(Expr::Float(a / b)),
                BinOp::Eq => Some(Expr::Bool(a == b)),
                BinOp::Ne => Some(Expr::Bool(a != b)),
                BinOp::Lt => Some(Expr::Bool(a < b)),
                BinOp::Le => Some(Expr::Bool(a <= b)),
                BinOp::Gt => Some(Expr::Bool(a > b)),
                BinOp::Ge => Some(Expr::Bool(a >= b)),
                _ => None,
            };
            if let Some(expr) = folded {
                return expr;
            }
        }
        (Expr::Bool(a), Expr::Bool(b)) => {
            let folded = match op {
                BinOp::And => Some(Expr::Bool(*a && *b)),
                BinOp::Or => Some(Expr::Bool(*a || *b)),
                BinOp::Eq => Some(Expr::Bool(a == b)),
                BinOp::Ne => Some(Expr::Bool(a != b)),
                _ => None,
            };
            if let Some(expr) = folded {
                return expr;
            }
        }
        (Expr::Str(a), Expr::Str(b)) => {
            let folded = match op {
                BinOp::Add => Some(Expr::Str(format!("{a}{b}"))),
                BinOp::Eq => Some(Expr::Bool(a == b)),
                BinOp::Ne => Some(Expr::Bool(a != b)),
                _ => None,
            };
            if let Some(expr) = folded {
                return expr;
            }
        }
        _ => {}
    }
    Expr::Binary { op, left: Box::new(left), right: Box::new(right) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[test]
    fn folds_constants_but_not_div_by_zero() {
        let prog = parse("fn main() -> int { return 1 + 2 * 3; }").unwrap();
        let opt = optimize(&prog);
        assert_eq!(opt.functions[0].body[0], Stmt::Return(Some(Expr::Int(7))));

        let prog = parse("fn main() -> int { return 1 / 0; }").unwrap();
        let opt = optimize(&prog);
        assert!(matches!(opt.functions[0].body[0], Stmt::Return(Some(Expr::Binary { .. }))));
    }
}
