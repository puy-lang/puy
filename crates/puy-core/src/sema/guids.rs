//! `TGUID` values the compiler makes (`docs/spec/stdlib/System/TGUID.md` chapter 4): the name
//! of an interface used as a value, and a string constant converted to `TGUID`.

use super::Sema;
use super::expr::err_expr;
use super::hir::{Expr, ExprKind};
use super::types::{Const, Ty, TypeId};
use crate::diagnostics::Code;
use crate::source::TextRange;

/// The value of a `TGUID` (`D1: Cardinal; D2, D3: Word; D4: array[0..7] of Byte`) of the 16 bytes
/// of a GUID in written order.
fn guid_const(g: &[u8; 16]) -> Const {
    let int = |bytes: &[u8]| {
        Const::Int(
            bytes
                .iter()
                .fold(0i128, |acc, b| (acc << 8) | i128::from(*b)),
        )
    };
    Const::Agg(vec![
        int(&g[0..4]),
        int(&g[4..6]),
        int(&g[6..8]),
        Const::Agg(
            g[8..16]
                .iter()
                .map(|b| Const::Int(i128::from(*b)))
                .collect(),
        ),
    ])
}

fn guid_expr(g: &[u8; 16], ty: Ty, span: TextRange) -> Expr {
    Expr {
        kind: ExprKind::Const { explicit: false },
        ty,
        value: Some(guid_const(g)),
        span,
    }
}

impl Sema<'_, '_> {
    /// `System.TGUID`, asked for like a name written in the file (the error type until the
    /// analysis runs again with the part of `System` that declares it), and in `System` itself
    /// found by its name.
    pub(super) fn tguid_type(&mut self, at: Option<TextRange>) -> Ty {
        if self.is_system_source() {
            return self.types.tguid().unwrap_or(Ty::Error);
        }
        self.system_pas_type("tguid", at).unwrap_or(Ty::Error)
    }

    /// The name of the interface `id` used as a value: its GUID as a `TGUID` constant. E0750
    /// when the interface has no GUID (`docs/spec/objects.md` 7.1).
    pub(super) fn intf_guid_value(
        &mut self,
        id: TypeId,
        range: TextRange,
        span: TextRange,
    ) -> Expr {
        let Some(g) = self.types.intf_guid(id) else {
            let name = self.tn(Ty::Intf(id));
            self.error(
                Code::E(750),
                format!("interface `{name}` has no GUID"),
                range,
            )
            .notes
            .push("write a GUID in the declaration: `interface ['{…}']`".into());
            return err_expr(span);
        };
        let ty = self.tguid_type(Some(range));
        if ty.is_error() {
            return err_expr(span);
        }
        guid_expr(&g, ty, span)
    }

    /// A string constant `e` converted to `target`, which is `TGUID`: the GUID it writes as
    /// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`, E0750 otherwise.
    pub(super) fn str_const_to_guid(&mut self, e: Expr, target: Ty) -> Expr {
        let text = match &e.value {
            Some(Const::Str(units)) => String::from_utf16_lossy(units),
            Some(Const::Char(c)) => String::from_utf16_lossy(&[*c]),
            _ => return err_expr(e.span),
        };
        match super::interfaces::parse_guid(&text) {
            Some(g) => guid_expr(&g, target, e.span),
            None => {
                self.error(Code::E(750), format!("invalid GUID `{text}`"), e.span);
                err_expr(e.span)
            }
        }
    }
}
