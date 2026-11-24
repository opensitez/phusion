// Expression CST → AST lowerer (stub — full implementation in Task 12)
// This module will be fleshed out once the PEG grammar is fully compiled.

use crate::ast::nodes::*;

pub fn lower_expr_placeholder(file: &str) -> Expression {
    Expression::NullLiteral {
        loc: SourceLocation::synthetic(file),
    }
}
