//! The fixes of E3019 (`docs/spec/objects.md` 3.2): what `puy fix` writes for `Free`, `Destroy`
//! and `FreeAndNil` of a reference counted class.
//!
//! `X := nil` lets go of the object at the same point, so it is `safe` wherever `X` can be
//! assigned. A `Free` (or `Destroy`) the routine executes nothing after is removed instead, with
//! its `try..finally` when the `finally` block holds nothing else: the routine lets go of the
//! variable at its end. Which ones can go is known only when the routine has been analyzed
//! ([`Sema::remove_last_frees`]).

use super::hir::*;
use super::{RoutineCtx, Sema};
use crate::diagnostics::{Code, Fix, TextEdit, deletion_range};
use crate::source::TextRange;
use crate::syntax::ast::AstNode;
use crate::syntax::{SyntaxElement, SyntaxKind, SyntaxNode, ast};

/// A `Free` / `Destroy` of a local variable or parameter of a reference counted class, reported
/// as E3019.
#[derive(Debug)]
pub(super) struct CountedFree {
    /// The statement.
    stmt: SyntaxNode,
    /// The primary position of the diagnostic.
    name: TextRange,
    /// The variable as written.
    text: String,
    var: VarId,
}

impl Sema<'_, '_> {
    /// The fix of E3019 for the statement at `stmt` that frees `target`: `target := nil`. It is a
    /// `suggestion` for a property (its setter runs) and where a comment in the statement would be
    /// lost, and there is none when `target` cannot be assigned.
    pub(super) fn nil_fix(&mut self, target: &ast::Expr, stmt: &SyntaxNode) -> Option<Fix> {
        let at = ast::trimmed_range(target.syntax());
        let range = ast::trimmed_range(stmt);
        let safe = if self.is_property_target(target) {
            if !self.is_writable_property(target) {
                return None;
            }
            false
        } else {
            let assignable = self.dry_run(|s| {
                let before = s.sink.len();
                s.lower_place(target, super::expr::PlaceUse::Assign)
                    .is_some_and(|(_, ty)| !ty.is_error())
                    && s.sink.len() == before
            });
            if !assignable {
                return None;
            }
            !has_comment(stmt, TextRange::new(range.start(), at.start()))
                && !has_comment(stmt, TextRange::new(at.end(), range.end()))
        };
        let var = self.src(at);
        let title = format!("replace with `{var} := nil`");
        let edits = vec![TextEdit::replace(
            self.input.file,
            range,
            format!("{var} := nil"),
        )];
        Some(if safe {
            Fix::safe(title, edits)
        } else {
            Fix::suggestion(title, edits)
        })
    }

    /// Remembers the `Free` / `Destroy` statement `stmt` (reported at `name`) for
    /// [`Sema::remove_last_frees`], if it frees a local variable (`target`, analyzed as `value`).
    pub(super) fn note_counted_free(
        &mut self,
        target: &ast::Expr,
        value: &Expr,
        stmt: &SyntaxNode,
        name: TextRange,
    ) {
        if self.dry_run > 0 || !matches!(target, ast::Expr::NameRef(_)) {
            return;
        }
        let ExprKind::Var(var) = value.kind else {
            return;
        };
        let text = self.src(ast::trimmed_range(target.syntax()));
        self.cur_mut().counted_frees.push(CountedFree {
            stmt: stmt.clone(),
            name,
            text,
            var,
        });
    }

    /// Replaces the fix of each `Free` of the finished routine `ctx` that has nothing to execute
    /// after it, except others that go too, with its removal.
    pub(super) fn remove_last_frees(&mut self, ctx: &RoutineCtx) {
        if ctx.has_syntax_errors {
            return;
        }
        let mut frees: Vec<&CountedFree> = ctx
            .counted_frees
            .iter()
            .filter(|f| released_at_end(f.var, ctx))
            .collect();
        // One that has to stay keeps those before it
        let edits = loop {
            let nodes: Vec<&SyntaxNode> = frees.iter().map(|f| &f.stmt).collect();
            let edits: Vec<_> = frees
                .iter()
                .map(|f| {
                    if self.follows_kept_object(f.var, &frees, ctx) {
                        return None;
                    }
                    self.removal(f, &nodes, ctx)
                })
                .collect();
            if edits.iter().all(Option::is_some) {
                break edits;
            }
            let mut keep = edits.iter().map(Option::is_some);
            frees.retain(|_| keep.next().expect("one edit for each"));
        };
        let file = self.input.file;
        for (f, fix) in frees.iter().zip(edits.into_iter().flatten()) {
            let reported = self.sink.iter_mut().find(|d| {
                d.code == Some(Code::E(3019))
                    && d.primary
                        .as_ref()
                        .is_some_and(|p| p.span.file == file && p.span.range == f.name)
            });
            if let Some(d) = reported {
                d.fixes = vec![fix];
            }
        }
    }

    /// Whether the routine lets go of another object, whose `Free` is not one of `frees`, before
    /// `var` at its end (`docs/design/lifetime.md` 3.8: in the order of declaration). The
    /// destructor of `var` could see that object destroyed (through a `[weak]` field).
    fn follows_kept_object(&self, var: VarId, frees: &[&CountedFree], ctx: &RoutineCtx) -> bool {
        ctx.vars[..var.0 as usize].iter().enumerate().any(|(i, v)| {
            let released = match v.kind {
                VarKind::Local | VarKind::Hidden => true,
                // One that is not written borrows its argument
                VarKind::Param(ast::ParamMode::Value) => v.written || v.captured || v.cell,
                _ => false,
            };
            released
                && self.types.holds_object(v.ty)
                && !frees.iter().any(|f| f.var.0 as usize == i)
        })
    }

    /// The fix removing `f`, when every one of `gone` is removed.
    fn removal(&self, f: &CountedFree, gone: &[&SyntaxNode], ctx: &RoutineCtx) -> Option<Fix> {
        if !ends_routine(&f.stmt, gone) || has_comment(&f.stmt, ast::trimmed_range(&f.stmt)) {
            return None;
        }
        let list = f.stmt.parent()?;
        if list.kind() == SyntaxKind::FINALLY_BLOCK && !leaves_statement(&list, gone) {
            let stmt = ast::TryStmt::cast(list.parent()?)?;
            let edit = self.unwrap_try(&stmt, gone, ctx)?;
            return Some(Fix::safe("remove the `try..finally`", vec![edit]));
        }
        if !is_list(&list) || !(leaves_statement(&list, gone) || is_routine_body(&list)) {
            return None;
        }
        let range = deletion_range(self.input.bytes, self.removable_range(&f.stmt)?);
        let member = self.src(f.name);
        Some(Fix::safe(
            format!("remove `{}.{member}`", f.text),
            vec![TextEdit::delete(self.input.file, range)],
        ))
    }

    /// The range of `stmt` with the `;` after it. `None` when a comment between them would be
    /// lost, or one after them on the line would be left without its statement.
    fn removable_range(&self, stmt: &SyntaxNode) -> Option<TextRange> {
        let range = ast::trimmed_range(stmt);
        let semicolon = semicolon_after(stmt);
        let end = semicolon.as_ref().map_or(range.end(), |s| s.end());
        let after = TextRange::new(range.end(), self.rest_of_line(end).end());
        (!has_comment_after(stmt, after)).then_some(TextRange::new(range.start(), end))
    }

    /// The edit replacing a `try..finally` whose `finally` block goes with the statements of its
    /// body, moved out to the column of `try`. `None` when they cannot stand there, or a comment
    /// of the `finally` block would be lost.
    fn unwrap_try(
        &self,
        stmt: &ast::TryStmt,
        gone: &[&SyntaxNode],
        ctx: &RoutineCtx,
    ) -> Option<TextEdit> {
        let node = stmt.syntax();
        let list = node.parent()?;
        if !is_list(&list) || !leaves_statement(node, gone) {
            return None;
        }
        // At the top level of a script, a variable shares its scope with the routines, which may
        // be declared after it (`docs/spec/semantics.md` 1.2)
        if self.is_script && ctx.is_main && list.kind() == SyntaxKind::SCRIPT {
            let clash = stmt.body().any(|s| {
                let names = match &s {
                    ast::Stmt::InlineVar(v) => v.names(),
                    ast::Stmt::InlineConst(c) => c.name().into_iter().collect(),
                    _ => Vec::new(),
                };
                names.iter().any(|t| {
                    let name = self.text(t).to_ascii_lowercase();
                    self.global_scope.iter().any(|(n, _)| *n == name)
                })
            });
            if clash {
                return None;
            }
        }
        let start = stmt.try_token()?.text_range();
        let finally = stmt.finally_block()?.finally_token()?.text_range().start();
        let whole = self.removable_range(node)?;
        if has_comment(
            node,
            TextRange::new(finally, ast::trimmed_range(node).end()),
        ) {
            return None;
        }
        let first = ast::trimmed_range(stmt.body().next()?.syntax());
        let last = stmt.body().last()?;
        let body = TextRange::new(start.end(), finally);
        let mut text = self.move_out(node, body, start, first);
        // The `;` after `end` separated the statement from what follows
        if semicolon_after(last.syntax()).is_none() && semicolon_after(node).is_some() {
            let end = ast::trimmed_range(last.syntax()).end();
            if has_comment(node, TextRange::new(end, finally)) {
                return None;
            }
            text.push(';');
        }
        // What is left on the line would become part of a `//` comment
        let ends_in_line_comment = tokens_in(node, body)
            .filter(|t| {
                !matches!(
                    t.kind(),
                    SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE | SyntaxKind::FINALLY_KW
                )
            })
            .last()
            .is_some_and(|t| {
                matches!(t.kind(), SyntaxKind::LINE_COMMENT | SyntaxKind::DOC_COMMENT)
            });
        if ends_in_line_comment && !self.src(self.rest_of_line(whole.end())).trim().is_empty() {
            return None;
        }
        Some(TextEdit::replace(self.input.file, whole, text))
    }

    /// The text of `body` (what is between `try` and `finally`), without the space around it and
    /// with its lines moved from the column of the statement `first` to that of `keyword`. A line
    /// that starts inside a token (a multi-line string or comment) is left as it is.
    fn move_out(
        &self,
        node: &SyntaxNode,
        body: TextRange,
        keyword: TextRange,
        first: TextRange,
    ) -> String {
        let (outer, inner) = match (self.indent(keyword), self.indent(first)) {
            (Some(o), Some(i)) if i.starts_with(&o) => (o, i),
            _ => (String::new(), String::new()),
        };
        let inside: Vec<TextRange> = tokens_in(node, body)
            .filter(|t| !matches!(t.kind(), SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE))
            .map(|t| t.text_range())
            .collect();
        let text = self.src(body);
        let mut out = String::new();
        let mut at = usize::from(body.start());
        for line in text.split_inclusive('\n') {
            let in_token = inside
                .iter()
                .any(|r| usize::from(r.start()) < at && at < usize::from(r.end()));
            match line.strip_prefix(&inner) {
                Some(rest) if !in_token => {
                    out.push_str(&outer);
                    out.push_str(rest);
                }
                _ => out.push_str(line),
            }
            at += line.len();
        }
        out.trim().to_string()
    }

    /// The indentation of the line of `range`, if nothing else is before `range` on it.
    fn indent(&self, range: TextRange) -> Option<String> {
        let start = usize::from(range.start());
        let line = self.input.bytes[..start]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        let indent = &self.input.bytes[line..start];
        indent
            .iter()
            .all(|b| matches!(b, b' ' | b'\t'))
            .then(|| String::from_utf8_lossy(indent).into_owned())
    }

    /// From `at` to the end of its line, without the line break.
    fn rest_of_line(&self, at: crate::source::TextSize) -> TextRange {
        let rest = &self.input.bytes[usize::from(at)..];
        let len = rest
            .iter()
            .position(|b| matches!(b, b'\n' | b'\r'))
            .unwrap_or(rest.len());
        TextRange::at(at, (len as u32).into())
    }
}

/// Whether the routine lets go of the variable at its end and nowhere else, so that a `Free` at
/// the end can be left to it. A variable an anonymous method captured lives as long as the method,
/// and a global variable until the program has ended, when the others are gone too.
fn released_at_end(var: VarId, ctx: &RoutineCtx) -> bool {
    let v = &ctx.vars[var.0 as usize];
    matches!(
        v.kind,
        VarKind::Local | VarKind::Param(ast::ParamMode::Value)
    ) && !v.cell
}

/// Whether the routine executes nothing after the statement `stmt`, whether it goes on or an
/// exception is raised, except the statements of `gone`.
fn ends_routine(stmt: &SyntaxNode, gone: &[&SyntaxNode]) -> bool {
    use SyntaxKind::*;
    let is_gone = |n: &SyntaxNode| gone.contains(&n);
    let mut cur = stmt.clone();
    while let Some(parent) = cur.parent() {
        let kind = parent.kind();
        if kind == TRY_STMT && ast::Stmt::cast(cur.clone()).is_some() {
            // In the body: the `finally` block runs next, or an exception runs a handler
            let Some(finally) = ast::TryStmt::cast(parent.clone()).and_then(|t| t.finally_block())
            else {
                return false;
            };
            if !finally.stmts().all(|s| is_gone(s.syntax())) {
                return false;
            }
        }
        if is_list(&parent) {
            let mut after = cur.clone();
            while let Some(next) = after.next_sibling() {
                if ast::Stmt::cast(next.clone()).is_some() && !is_gone(&next) {
                    return false;
                }
                after = next;
            }
            if is_routine_body(&parent) {
                return true;
            }
        } else if !matches!(
            kind,
            IF_STMT | ELSE_BRANCH | CASE_STMT | CASE_ARM | EXCEPTION_HANDLER
        ) {
            // A loop comes back to the statement
            return false;
        }
        cur = parent;
    }
    false
}

/// A node holding a list of statements that runs once.
fn is_list(node: &SyntaxNode) -> bool {
    use SyntaxKind::*;
    matches!(
        node.kind(),
        COMPOUND_STMT
            | TRY_STMT
            | FINALLY_BLOCK
            | EXCEPT_BLOCK
            | HANDLER_ELSE
            | CASE_ELSE
            | SCRIPT
            | INIT_SECTION
            | FINAL_SECTION
    )
}

/// The statements of a routine, the main block or a section of a unit.
fn is_routine_body(list: &SyntaxNode) -> bool {
    use SyntaxKind::*;
    match list.kind() {
        SCRIPT | INIT_SECTION | FINAL_SECTION => true,
        COMPOUND_STMT => list
            .parent()
            .is_some_and(|p| matches!(p.kind(), PROGRAM | ROUTINE_BODY)),
        _ => false,
    }
}

/// Whether `list` has a statement that is not in `gone`.
fn leaves_statement(list: &SyntaxNode, gone: &[&SyntaxNode]) -> bool {
    list.children()
        .any(|n| ast::Stmt::cast(n.clone()).is_some() && !gone.contains(&&n))
}

/// The `;` after a statement.
fn semicolon_after(stmt: &SyntaxNode) -> Option<TextRange> {
    let mut next = stmt.next_sibling_or_token();
    while let Some(e) = next {
        match e.kind() {
            SyntaxKind::SEMICOLON => return Some(e.text_range()),
            k if k.is_trivia() => next = e.next_sibling_or_token(),
            _ => return None,
        }
    }
    None
}

/// Whether `range`, which starts where `stmt` ends, has a comment as [`has_comment`] finds them.
/// It may go past the parent of `stmt`, so the tokens are followed from there rather than searched
/// for in the whole file.
fn has_comment_after(stmt: &SyntaxNode, range: TextRange) -> bool {
    let root = stmt.ancestors().last().expect("a node is its own ancestor");
    let first = root.token_at_offset(range.start()).right_biased();
    std::iter::successors(first, |t| t.next_token())
        .take_while(|t| t.text_range().start() < range.end())
        .any(|t| is_comment(t.kind()))
}

/// The tokens of `node` that overlap `range`.
fn tokens_in(
    node: &SyntaxNode,
    range: TextRange,
) -> impl Iterator<Item = crate::syntax::SyntaxToken> {
    node.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(move |t| {
            t.text_range()
                .intersect(range)
                .is_some_and(|r| !r.is_empty())
        })
}

/// Whether `range` of `node` has a comment, a directive or code a directive leaves out.
fn has_comment(node: &SyntaxNode, range: TextRange) -> bool {
    tokens_in(node, range).any(|t| is_comment(t.kind()))
}

fn is_comment(kind: SyntaxKind) -> bool {
    kind.is_trivia() && !matches!(kind, SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE)
}
