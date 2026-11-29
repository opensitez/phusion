use std::collections::BTreeSet;

use crate::ast::nodes::{Argument, ArgumentDecl, Expression};
use crate::diagnostics::DiagnosticCollector;

use super::{emit_ctx, expr_gen};

/// The PHP parameter names and CF input types of a statically resolved declaration.
#[derive(Clone)]
pub(super) struct CallSignature(Vec<(String, Option<String>)>);

impl CallSignature {
    pub fn from_formals(args: &[ArgumentDecl]) -> Self {
        Self(
            args.iter()
                .map(|arg| {
                    (
                        emit_ctx::php_ident(&arg.name),
                        arg.type_hint
                            .as_deref()
                            .map(|ty| ty.trim().to_ascii_lowercase()),
                    )
                })
                .collect(),
        )
    }

    /// Bind in evaluation order. Only emit values once the whole call can be bound.
    pub fn bind(
        &self,
        args: &[Argument],
        file: &str,
        diag: &mut DiagnosticCollector,
    ) -> Option<String> {
        let actual = call_arguments(args)?;
        let mut supplied = BTreeSet::new();
        let mut named = false;
        let mut bound = Vec::with_capacity(actual.len());
        for (position, (name, value)) in actual.into_iter().enumerate() {
            let (parameter, name) = match name {
                None if !named => (self.0.get(position), None),
                None => return None,
                Some(name) => {
                    named = true;
                    let key = emit_ctx::php_ident(name);
                    let parameter = self.0.iter().find(|(name, _)| name == &key)?;
                    (Some(parameter), Some(key))
                }
            };
            let mut coercion = None;
            if let Some((parameter, ty)) = parameter {
                if !supplied.insert(parameter) {
                    return None;
                }
                coercion = if let Some(ty) = ty.as_deref() {
                    argument_coercion(ty, value)?
                } else {
                    None
                };
            }
            bound.push((name, value, coercion));
        }

        Some(
            bound
                .into_iter()
                .map(|(name, expr, coerce)| {
                    let value = emit_argument(expr, coerce, file, diag);
                    match name {
                        Some(name) => format!("{name}: {value}"),
                        None => value,
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
        )
    }
}

fn emit_argument(
    expr: &Expression,
    coerce: Option<&str>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if matches!(coerce, Some("bool" | "boolean")) {
        if let Expression::StringLiteral { value, .. } = expr {
            match value
                .trim_matches([' ', '\t', '\n', '\r', '\0', '\u{000b}'])
                .to_ascii_lowercase()
                .as_str()
            {
                "no" | "false" | "0" => return "false".into(),
                "yes" | "true" | "1" => return "true".into(),
                _ => {}
            }
        }
    }
    let value = expr_gen::emit_expr(expr, file, diag);
    match coerce {
        Some(ty) => format!("\\Cf\\coerce_param_value({value}, '{ty}')"),
        None => value,
    }
}

fn call_arguments(args: &[Argument]) -> Option<Vec<(Option<&str>, &Expression)>> {
    if let [Argument::Named { name, value }] = args {
        if name.eq_ignore_ascii_case("argumentcollection") {
            return match value {
                Expression::ArrayLiteral { elements, .. } => {
                    Some(elements.iter().map(|expr| (None, expr)).collect())
                }
                Expression::StructLiteral { entries, .. } => entries
                    .iter()
                    .map(|(key, expr)| match key {
                        Expression::StringLiteral { value, .. } => {
                            Some((Some(value.as_str()), expr))
                        }
                        _ => None,
                    })
                    .collect(),
                _ => None,
            };
        }
    }
    args.iter()
        .map(|arg| match arg {
            Argument::Positional(value) => Some((None, value)),
            Argument::Named { name, value } if !name.eq_ignore_ascii_case("argumentcollection") => {
                Some((Some(name.as_str()), value))
            }
            _ => None,
        })
        .collect()
}

/// Keep the same CF conversion as the runtime binder without reflecting a known signature.
fn argument_coercion<'a>(ty: &'a str, value: &Expression) -> Option<Option<&'a str>> {
    let direct = match ty {
        "" | "any" => true,
        "string" => matches!(value, Expression::StringLiteral { .. }),
        "boolean" | "bool" => matches!(value, Expression::BoolLiteral { .. }),
        "numeric" | "number" | "float" | "double" => {
            matches!(value, Expression::NumberLiteral { .. })
        }
        "integer" | "int" => matches!(value, Expression::NumberLiteral { value, .. }
            if value.fract() == 0.0 && value.abs() < 1e15),
        "array" | "struct" | "query" | "xml" | "date" | "time" | "binary" | "function" | "uuid"
        | "guid" | "variablename" => false,
        _ => return None,
    };
    Some((!direct && !matches!(value, Expression::NullLiteral { .. })).then_some(ty))
}
