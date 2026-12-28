//! Parser (`docs/spec/grammar.md`). Performs error recovery and reports multiple errors together.
//!
//! - Builds a lossless CST (rowan). Trivia between token X and the next token Y goes under their lowest common ancestor
//!   (2.3). In the implementation, trivia is first emitted when a node is started or a token is consumed.
//! - Lexical `ERROR` tokens are treated like trivia (chapter 3).
//! - Expressions use Pratt parsing. The nesting limit is 256 (E0413).

mod recovery;

use std::borrow::Cow;

use rowan::{Checkpoint, GreenNodeBuilder};

use crate::diagnostics::{Code, Diagnostic, DiagnosticSink, Fix, Severity, Stage, TextEdit};
use crate::directives::{DirectiveOutput, Placement};
use crate::lexer::{self, Token};
use crate::source::{FileId, Span, TextRange, TextSize};
use crate::syntax::{SyntaxKind, SyntaxNode};
use SyntaxKind::*;

/// The notes of E3401 `attributes are not allowed here` (`docs/spec/attributes.md` 8).
pub(crate) const ATTRIBUTE_PLACES_NOTE: &str = "attributes can be written on types, fields, methods, properties, parameters, variables and top-level routines";

/// Parser input.
pub struct ParseInput<'a> {
    pub file: FileId,
    pub bytes: &'a [u8],
    pub tokens: &'a [Token],
    pub directives: &'a DirectiveOutput,
    /// A file stopped on E0001 (not parsed).
    pub invalid_utf8: bool,
}

/// Parser result.
pub struct ParseOutput {
    pub root: SyntaxNode,
}

/// Nesting limit (chapter 3).
pub const MAX_NESTING: usize = 256;

pub fn parse(input: &ParseInput<'_>, sink: &mut DiagnosticSink) -> ParseOutput {
    let mut p = Parser {
        file: input.file,
        bytes: input.bytes,
        tokens: Cow::Borrowed(input.tokens),
        pos: 0,
        last_end: 0,
        builder: GreenNodeBuilder::new(),
        diags: Vec::new(),
        directives: input.directives,
        depth: 0,
        nesting_reported: false,
        open_blocks: Vec::new(),
        closing_all: false,
        in_program_decls: false,
        routine_depth: 0,
        class_depth: 0,
        routines_too_deep: false,
        bodyless: Vec::new(),
        last_was_hole: false,
        diag_found_at: Vec::new(),
        attr_start: None,
    };
    if input.invalid_utf8 {
        p.parse_invalid_utf8_file();
    } else {
        p.parse_source_file();
    }
    let green = std::mem::replace(&mut p.builder, GreenNodeBuilder::new()).finish();
    let root = SyntaxNode::new_root(green);
    let mut diags = std::mem::take(&mut p.diags);
    let mut found_at = std::mem::take(&mut p.diag_found_at);
    debug_assert_eq!(diags.len(), found_at.len());
    for d in p.post_pass(&root) {
        let at = d.primary.as_ref().map(|l| l.span.range.start());
        diags.push(d);
        found_at.push(at);
    }
    // When everything up to the end of the file was skipped at the nested-routine limit, do not cascade diagnostics for
    // missing tokens (`begin`, `end`, `.`) at the end of the outer body or program (`grammar.md` chapter 3)
    let eof_start = TextSize::from(input.tokens.last().map_or(0, |t| t.start()));
    let routines_too_deep = p.routines_too_deep;
    for (d, at) in diags.into_iter().zip(found_at) {
        if routines_too_deep && at == Some(eof_start) && d.code != Some(Code::E(413)) {
            continue;
        }
        // When `INACTIVE` from E0203 runs to the end of the file, suppress syntax errors after its start
        // (`grammar.md` chapter 3). The `primary` of a diagnostic that supplied a token is the end of the previous token,
        // so also check the position of the token that was found (`EOF`, etc.).
        if let Some(limit) = input.directives.suppress_after
            && d.severity == Severity::Error
            && (at.is_some_and(|a| a >= limit)
                || d.primary
                    .as_ref()
                    .is_some_and(|l| l.span.range.start() >= limit))
        {
            continue;
        }
        sink.push(d);
    }
    ParseOutput { root }
}

/// `cst` dump (chapter 5).
pub fn dump_cst(root: &SyntaxNode) -> String {
    let mut out = String::new();
    dump_node(root, 0, &mut out);
    out
}

fn dump_node(node: &SyntaxNode, indent: usize, out: &mut String) {
    use rowan::NodeOrToken;
    out.push_str(&format!(
        "{}{}@{}..{}\n",
        "  ".repeat(indent),
        node.kind().name(),
        u32::from(node.text_range().start()),
        u32::from(node.text_range().end())
    ));
    for child in node.children_with_tokens() {
        match child {
            NodeOrToken::Node(n) => dump_node(&n, indent + 1, out),
            NodeOrToken::Token(t) => {
                out.push_str(&format!(
                    "{}{}@{}..{} {}\n",
                    "  ".repeat(indent + 1),
                    t.kind().name(),
                    u32::from(t.text_range().start()),
                    u32::from(t.text_range().end()),
                    lexer::debug_text(t.text().as_bytes())
                ));
            }
        }
    }
}

struct Parser<'a> {
    file: FileId,
    bytes: &'a [u8],
    /// The tokens; copied only when a `>=` closing type arguments is split
    /// ([`Parser::split_ge`]).
    tokens: Cow<'a, [Token]>,
    /// Index of the next token to read (may point at trivia).
    pos: usize,
    /// End of the last consumed (non-trivia) token.
    last_end: u32,
    builder: GreenNodeBuilder<'static>,
    diags: Vec<Diagnostic>,
    directives: &'a DirectiveOutput,
    depth: usize,
    /// The limit overrun has been reported (not repeated at the same depth).
    nesting_reported: bool,
    /// Open blocks (`begin` / `repeat`). Used for diagnostics on unclosed blocks.
    open_blocks: Vec<(SyntaxKind, TextRange)>,
    /// In the middle of closing all blocks at `.` / `EOF`.
    closing_all: bool,
    /// Reading the declaration part of a `program` (guesses a missing `begin`).
    in_program_decls: bool,
    /// Number of routine bodies currently being read (for the limit on nested routines).
    routine_depth: usize,
    /// The depth of class bodies being read (nested types; E0413 past [`MAX_NESTING`]).
    class_depth: usize,
    /// Skipped to the end of the file at the nested-routine limit (E0413).
    routines_too_deep: bool,
    /// `ROUTINE_DECL`s with neither a body nor `forward` (to decide the E0411 fix).
    bodyless: Vec<BodylessDecl>,
    /// The last consumed item was a fill-in for a lexical error (a token supplied right after it gets no diagnostic).
    last_was_hole: bool,
    /// Start position of the current token when each diagnostic in `diags` was issued (used to suppress after E0203).
    diag_found_at: Vec<Option<TextSize>>,
    /// Where the attributes read before a declaration start (`parse_leading_attributes`): the
    /// declaration's node starts there, so the `ATTRIBUTE_LIST`s are its first children.
    attr_start: Option<Checkpoint>,
}

struct BodylessDecl {
    /// Range of the `ROUTINE_DECL`.
    range: TextRange,
    /// Name (lowercase).
    name: String,
    /// Position of the name.
    name_range: TextRange,
    /// Right after the last `;` (where ` forward;` is inserted).
    insert_at: TextSize,
    /// Whether it is at the top level of a script.
    in_script: bool,
}

/// Synchronizing tokens (chapter 3).
fn is_sync(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SEMICOLON
            | END_KW
            | BEGIN_KW
            | UNTIL_KW
            | ELSE_KW
            | EXCEPT_KW
            | FINALLY_KW
            | DOT
            | EOF
            | CONST_KW
            | VAR_KW
            | TYPE_KW
            | PROCEDURE_KW
            | FUNCTION_KW
            | IF_KW
            | WHILE_KW
            | REPEAT_KW
            | FOR_KW
            | USES_KW
            | PROGRAM_KW
            | UNIT_KW
            | INTERFACE_KW
            | IMPLEMENTATION_KW
            | INITIALIZATION_KW
            | FINALIZATION_KW
    )
}

/// Start of a statement (as defined in chapter 3).
fn is_stmt_start(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        IDENT
            | BEGIN_KW
            | IF_KW
            | WHILE_KW
            | REPEAT_KW
            | FOR_KW
            | VAR_KW
            | CONST_KW
            | INHERITED_KW
            | CASE_KW
            | TRY_KW
            | RAISE_KW
            | WITH_KW
            | GOTO_KW
            | ASM_KW
    )
}

/// Tokens that can start an expression.
fn can_start_expr(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        IDENT
            | STRING_KW
            | INT_LIT
            | FLOAT_LIT
            | STRING_LIT
            | NIL_KW
            | L_PAREN
            | INHERITED_KW
            | NOT_KW
            | MINUS
            | PLUS
            | AT
            | L_BRACK
    )
}

/// Start of a declaration (including M2-and-later and removed sections).
fn is_decl_start(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        CONST_KW
            | VAR_KW
            | PROCEDURE_KW
            | FUNCTION_KW
            | TYPE_KW
            | LABEL_KW
            | RESOURCESTRING_KW
            | THREADVAR_KW
            | EXPORTS_KW
            | CONSTRUCTOR_KW
            | DESTRUCTOR_KW
            | CLASS_KW
            | PROPERTY_KW
    )
}

/// Names of directives that can be attached to routines (1.3).
fn routine_directive_kind(lower: &str) -> Option<SyntaxKind> {
    Some(match lower {
        "forward" => FORWARD_KW,
        "overload" => OVERLOAD_KW,
        "deprecated" => DEPRECATED_KW,
        "experimental" => EXPERIMENTAL_KW,
        "platform" => PLATFORM_KW,
        "external" => EXTERNAL_KW,
        // The body is a Rust function of an extension (`docs/spec/extensions.md`)
        "native" => NATIVE_KW,
        "varargs" => VARARGS_KW,
        "cdecl" => CDECL_KW,
        "stdcall" => STDCALL_KW,
        "safecall" => SAFECALL_KW,
        // `assembler` is treated like `asm` (E3008), so re-tag it as `ASM_KW`
        "assembler" => ASM_KW,
        "register" => REGISTER_KW,
        "pascal" => PASCAL_KW,
        "winapi" => WINAPI_KW,
        "export" => EXPORT_KW,
        "near" => NEAR_KW,
        "far" => FAR_KW,
        "local" => LOCAL_KW,
        _ => return None,
    })
}

/// Tokens that may follow the `>` closing type arguments in an expression
/// (`docs/spec/grammar.md` 1.5): those that end an expression, and the binary operators that
/// cannot start an expression (so they cannot start the right operand of a second comparison).
fn follows_type_args(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        L_PAREN
            | DOT
            | R_PAREN
            | R_BRACK
            | SEMICOLON
            | COMMA
            | COLON
            | ASSIGN
            | EQ
            | NE
            | THEN_KW
            | DO_KW
            | OF_KW
            | TO_KW
            | DOWNTO_KW
            | ELSE_KW
            | END_KW
            | UNTIL_KW
            | EOF
            | AND_KW
            | OR_KW
            | XOR_KW
            | STAR
            | SLASH
            | DIV_KW
            | MOD_KW
            | SHL_KW
            | SHR_KW
            | IN_KW
            | IS_KW
            | AS_KW
            | LT
            | GT
            | LE
            | GE
    )
}

/// The precedence of a binary operator, or `None` for a token that is not one.
pub(crate) fn binary_prec(kind: SyntaxKind) -> Option<u8> {
    Some(match kind {
        EQ | NE | LT | GT | LE | GE | IN_KW | IS_KW => 1,
        PLUS | MINUS | OR_KW | XOR_KW => 2,
        STAR | SLASH | DIV_KW | MOD_KW | AND_KW | SHL_KW | SHR_KW | AS_KW => 3,
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    // ---- Reading tokens ----

    fn index_of_nth(&self, n: usize) -> usize {
        let mut i = self.pos;
        let mut seen = 0;
        loop {
            let k = self.tokens[i].kind;
            if k == EOF {
                return i;
            }
            if !k.is_skipped_by_parser() {
                if seen == n {
                    return i;
                }
                seen += 1;
            }
            i += 1;
        }
    }

    fn current(&self) -> SyntaxKind {
        self.tokens[self.index_of_nth(0)].kind
    }

    fn nth(&self, n: usize) -> SyntaxKind {
        self.tokens[self.index_of_nth(n)].kind
    }

    fn current_tok(&self) -> Token {
        self.tokens[self.index_of_nth(0)]
    }

    fn at(&self, kind: SyntaxKind) -> bool {
        self.current() == kind
    }

    fn at_eof(&self) -> bool {
        self.current() == EOF
    }

    fn text_of(&self, tok: Token) -> &'a str {
        std::str::from_utf8(&self.bytes[tok.start() as usize..tok.end() as usize]).unwrap_or("")
    }

    /// Spelling of the current token (lowercase).
    fn current_lower(&self) -> String {
        self.text_of(self.current_tok()).to_ascii_lowercase()
    }

    /// Whether the current token is this identifier (case-insensitive).
    fn at_ident(&self, lower: &str) -> bool {
        self.at(IDENT) && self.current_lower() == lower
    }

    fn span(&self, range: TextRange) -> Span {
        Span::new(self.file, range)
    }

    /// Emits trivia not yet emitted.
    fn emit_pending(&mut self) {
        let upto = self.index_of_nth(0);
        while self.pos < upto {
            let t = self.tokens[self.pos];
            self.emit_token(t, t.kind);
            self.pos += 1;
        }
    }

    fn emit_token(&mut self, tok: Token, kind: SyntaxKind) {
        let text = std::str::from_utf8(&self.bytes[tok.start() as usize..tok.end() as usize]);
        // Invalid UTF-8 only occurs in E0001 files, which are handled on a separate path
        let text = text.unwrap_or("");
        self.builder.token(kind.into(), text);
    }

    fn bump(&mut self) {
        let kind = self.current();
        self.bump_as(kind);
    }

    /// Consumes the current token, re-tagging its kind (context-sensitive directives).
    fn bump_as(&mut self, kind: SyntaxKind) {
        self.emit_pending();
        let tok = self.tokens[self.pos];
        debug_assert!(!tok.kind.is_skipped_by_parser());
        self.emit_token(tok, kind);
        self.last_end = tok.end();
        self.last_was_hole = false;
        if tok.kind != EOF {
            self.pos += 1;
        }
    }

    /// Splits the current `>=` into `>` and `=`, each keeping its own character's range: a `>`
    /// closing type parameters or arguments directly followed by `=` (`docs/spec/generics.md`
    /// 1.3).
    fn split_ge(&mut self) {
        let i = self.index_of_nth(0);
        let ge = self.tokens[i];
        debug_assert_eq!(ge.kind, GE);
        let mid = ge.start() + 1;
        let tokens = self.tokens.to_mut();
        tokens[i] = Token::new(GT, ge.start(), mid);
        tokens.insert(i + 1, Token::new(EQ, mid, ge.end()));
    }

    fn bump_eof(&mut self) {
        self.emit_pending();
        let tok = self.tokens[self.pos];
        debug_assert_eq!(tok.kind, EOF);
        self.emit_token(tok, EOF);
    }

    fn start_node(&mut self, kind: SyntaxKind) {
        self.emit_pending();
        self.builder.start_node(kind.into());
    }

    /// Starts a node without flushing preceding lexical `ERROR` tokens. The `ERROR` tokens stay inside the
    /// node, and `parse_expr_or_missing` turns them into a fill-in `ERROR` node.
    fn start_node_keeping_lex_error(&mut self, kind: SyntaxKind) {
        let upto = self.index_of_nth(0);
        let first = (self.pos..upto)
            .find(|&i| self.tokens[i].kind == ERROR)
            .unwrap_or(upto);
        while self.pos < first {
            let t = self.tokens[self.pos];
            self.emit_token(t, t.kind);
            self.pos += 1;
        }
        self.builder.start_node(kind.into());
    }

    fn finish_node(&mut self) {
        self.builder.finish_node();
    }

    fn checkpoint(&mut self) -> Checkpoint {
        self.emit_pending();
        self.builder.checkpoint()
    }

    /// Places a checkpoint without flushing preceding lexical `ERROR` tokens. Used by `parse_simple_stmt` to put
    /// a fill-in at the start of a statement (the `é` in `é := 1;`) inside the statement node.
    fn checkpoint_keeping_lex_error(&mut self) -> Checkpoint {
        let upto = self.index_of_nth(0);
        let first = (self.pos..upto)
            .find(|&i| self.tokens[i].kind == ERROR)
            .unwrap_or(upto);
        while self.pos < first {
            let t = self.tokens[self.pos];
            self.emit_token(t, t.kind);
            self.pos += 1;
        }
        self.builder.checkpoint()
    }

    fn start_node_at(&mut self, cp: Checkpoint, kind: SyntaxKind) {
        self.builder.start_node_at(cp, kind.into());
    }

    /// Whether there is a lexical `ERROR` token before the current position.
    fn pending_has_lex_error(&self) -> bool {
        let upto = self.index_of_nth(0);
        self.tokens[self.pos..upto].iter().any(|t| t.kind == ERROR)
    }

    /// Whether, where an expression start is required, the preceding lexical `ERROR` token becomes a fill-in (`grammar.md` chapter 3).
    /// If the `ERROR` token has a literal shape (`0x1F`, `0then`, `$FFG`, `'abc`, `#`), it is always a fill-in.
    /// Otherwise it becomes a fill-in only when the next token cannot start an expression, or when there is a newline
    /// between the `ERROR` token and the next token; when the expression continues on the same line (the `G` in `$G`),
    /// that expression is read normally.
    fn lex_hole_wanted(&self) -> bool {
        if !self.pending_has_lex_error() {
            return false;
        }
        let upto = self.index_of_nth(0);
        let errors = (self.pos..upto).filter(|&i| self.tokens[i].kind == ERROR);
        let mut last = self.pos;
        for i in errors {
            last = i;
            if self.lex_error_is_literal_like(self.tokens[i]) {
                return true;
            }
        }
        if !can_start_expr(self.current()) {
            return true;
        }
        self.tokens[last..upto].iter().any(|t| t.kind == NEWLINE)
    }

    /// Whether a lexical `ERROR` token has the shape of a broken literal (starts with a digit, a digit right after `$` / `%`,
    /// or starts with `'` or `#`).
    fn lex_error_is_literal_like(&self, tok: Token) -> bool {
        let bytes = &self.bytes[tok.start() as usize..tok.end() as usize];
        match bytes.first() {
            Some(b'0'..=b'9' | b'\'' | b'#') => true,
            Some(b'$') => bytes.get(1).is_some_and(|b| b.is_ascii_hexdigit()),
            Some(b'%') => bytes.get(1).is_some_and(|b| matches!(b, b'0' | b'1')),
            _ => false,
        }
    }

    /// Turns lexical `ERROR` tokens into a fill-in expression of the error type (an `ERROR` node).
    fn lex_error_hole(&mut self) {
        let upto = self.index_of_nth(0);
        let Some(first) = (self.pos..upto).find(|&i| self.tokens[i].kind == ERROR) else {
            return;
        };
        while self.pos < first {
            let t = self.tokens[self.pos];
            self.emit_token(t, t.kind);
            self.pos += 1;
        }
        self.builder.start_node(ERROR_NODE.into());
        while self.pos < upto && self.tokens[self.pos].kind == ERROR {
            let t = self.tokens[self.pos];
            self.emit_token(t, t.kind);
            self.last_end = t.end();
            self.pos += 1;
        }
        self.builder.finish_node();
        self.last_was_hole = true;
    }

    // ---- Diagnostics ----

    fn push_diag(&mut self, d: Diagnostic) {
        self.diag_found_at
            .push(Some(TextSize::from(self.current_tok().start())));
        self.diags.push(d);
    }

    fn error_at(
        &mut self,
        code: Code,
        msg: impl Into<String>,
        range: TextRange,
    ) -> &mut Diagnostic {
        let d = Diagnostic::error(code, msg, Stage::Parser).with_primary(self.span(range), "");
        self.diag_found_at
            .push(Some(TextSize::from(self.current_tok().start())));
        self.diags.push(d);
        self.diags.last_mut().unwrap()
    }

    fn found_text(&self, tok: Token) -> String {
        if tok.kind == EOF {
            "end of file".to_string()
        } else {
            format!("`{}`", self.text_of(tok))
        }
    }

    /// Insertion string for a supplied token (the whitespace rule in chapter 3).
    fn insertion_text(&self, at: u32, text: &str) -> String {
        if !text.bytes().next().is_some_and(|b| b.is_ascii_alphabetic()) {
            return text.to_string();
        }
        // Alphabetic words (`then`, `begin`, `end`, etc.) get one space added unless whitespace surrounds them,
        // but not when followed by `;` / `.` / `)` / `,` / `]` (`grammar.md` chapter 3)
        let before = at > 0 && !self.bytes[at as usize - 1].is_ascii_whitespace();
        let after = (at as usize) < self.bytes.len() && {
            let b = self.bytes[at as usize];
            !b.is_ascii_whitespace() && !matches!(b, b';' | b'.' | b')' | b',' | b']')
        };
        format!(
            "{}{}{}",
            if before { " " } else { "" },
            text,
            if after { " " } else { "" }
        )
    }

    /// E0400 for a supplied token (primary is the insertion point, secondary is the token found, the fix is the insertion).
    fn supply_diag(&mut self, code: Code, msg: String, insert: Option<&str>) {
        if self.pending_has_lex_error() || self.last_was_hole {
            return;
        }
        let at = self.last_end;
        let found = self.current_tok();
        let mut d = Diagnostic::error(code, msg, Stage::Parser)
            .with_primary(self.span(TextRange::empty(at.into())), "");
        if found.kind != EOF {
            d = d.with_secondary(self.span(found.range), "found here");
        }
        if let Some(text) = insert {
            let ins = self.insertion_text(at, text);
            d = d.with_fix(Fix::safe(
                format!("insert `{text}`"),
                vec![TextEdit::insert(self.file, at.into(), ins)],
            ));
        }
        self.push_diag(d);
    }

    /// Supplies the expected token when it is missing (`expected `…`, found `…``).
    fn supply(&mut self, text: &str) {
        let msg = format!(
            "expected `{}`, found {}",
            text,
            self.found_text(self.current_tok())
        );
        self.supply_diag(Code::E(400), msg, Some(text));
    }

    /// Skips up to the expected token (an `ERROR` node). Consumes `kind` and returns true if found.
    fn skip_until(&mut self, kind: Option<SyntaxKind>, extra_sync: &[SyntaxKind]) -> bool {
        if self.at_eof() {
            return false;
        }
        let stops = |cur: SyntaxKind| {
            Some(cur) == kind || cur == EOF || is_sync(cur) || extra_sync.contains(&cur)
        };
        // Create an `ERROR` node only when there are tokens to skip (no childless nodes; 2.2)
        if !stops(self.current()) {
            self.start_node(ERROR_NODE);
            while !stops(self.current()) {
                self.bump();
            }
            self.finish_node();
        }
        // If it stopped at a synchronizing token without skipping anything, the caller advances one token (progress guarantee)
        if Some(self.current()) == kind {
            self.bump();
            return true;
        }
        false
    }

    /// Expects `kind`. Consumes it if present. Otherwise supplies it if possible (diagnostic and fix),
    /// else skips to a synchronizing token. Returns whether `kind` was consumed.
    fn expect(
        &mut self,
        kind: SyntaxKind,
        continuation: &[SyntaxKind],
        extra_sync: &[SyntaxKind],
    ) -> bool {
        if self.at(kind) {
            self.bump();
            return true;
        }
        let text = kind.token_text().unwrap_or("?");
        let cur = self.current();
        if is_sync(cur)
            || continuation.contains(&cur)
            || extra_sync.contains(&cur)
            || (continuation.contains(&IDENT) && is_stmt_start(cur))
        {
            self.supply(text);
            return false;
        }
        if !self.pending_has_lex_error() {
            let tok = self.current_tok();
            let msg = format!("expected `{}`, found {}", text, self.found_text(tok));
            self.error_at(Code::E(400), msg, tok.range);
        }
        self.skip_until(Some(kind), extra_sync)
    }

    /// Increments the nesting depth. Past the limit, reports E0413 and returns false.
    fn enter(&mut self) -> bool {
        if self.depth >= MAX_NESTING {
            let tok = self.current_tok();
            // Consecutive overruns at the same depth (expression and statement, condition and body of the same statement) are reported once
            if !self.at_eof() && !self.nesting_reported {
                self.nesting_reported = true;
                self.error_at(Code::E(413), "nesting is too deep (limit 256)", tok.range)
                    .notes
                    .push("split the expression or statement into smaller ones, using variables or routines".into());
            }
            return false;
        }
        self.depth += 1;
        true
    }

    fn leave(&mut self) {
        self.depth -= 1;
        if self.depth < MAX_NESTING {
            self.nesting_reported = false;
        }
    }

    // ---- File ----

    fn parse_invalid_utf8_file(&mut self) {
        self.builder.start_node(SOURCE_FILE.into());
        let n = self.tokens.len();
        if n > 1 {
            self.builder.start_node(ERROR_NODE.into());
            for i in 0..n - 1 {
                let t = self.tokens[i];
                let text =
                    String::from_utf8_lossy(&self.bytes[t.start() as usize..t.end() as usize])
                        .into_owned();
                // Turning invalid bytes into U+FFFD changes the length, so embed the raw bytes as the string
                let raw = unsafe {
                    std::str::from_utf8_unchecked(&self.bytes[t.start() as usize..t.end() as usize])
                };
                let _ = text;
                self.builder.token(t.kind.into(), raw);
            }
            self.builder.finish_node();
        }
        let eof = self.tokens[n - 1];
        self.builder.token(EOF.into(), "");
        let _ = eof;
        self.builder.finish_node();
    }

    fn parse_source_file(&mut self) {
        // Start the root before emitting trivia (leading trivia is a direct child of SOURCE_FILE)
        self.builder.start_node(SOURCE_FILE.into());
        match self.current() {
            PROGRAM_KW => self.parse_program(),
            UNIT_KW => self.parse_unit(),
            LIBRARY_KW => {
                let tok = self.current_tok();
                self.start_node(SCRIPT);
                self.error_at(
                    Code::E(3011),
                    "`library` is not supported in Puy",
                    tok.range,
                )
                .notes
                .push(
                    "Puy has no DLLs; extend it with the Rust extension mechanism instead".into(),
                );
                self.start_node(ERROR_NODE);
                while !self.at_eof() {
                    self.bump();
                }
                self.finish_node();
                self.bump_eof();
                self.finish_node();
            }
            _ => self.parse_script(),
        }
        self.finish_node();
    }

    fn parse_program(&mut self) {
        self.start_node(PROGRAM);
        // ProgramHeader
        self.start_node(PROGRAM_HEADER);
        self.bump(); // program
        if self.at(IDENT) {
            self.bump();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        if self.at(L_PAREN) {
            self.start_node(PROGRAM_PARAMS);
            self.bump();
            self.parse_ident_list_plain();
            self.expect(R_PAREN, &[SEMICOLON], &[]);
            self.finish_node();
        }
        self.expect(
            SEMICOLON,
            &[
                USES_KW,
                BEGIN_KW,
                CONST_KW,
                VAR_KW,
                PROCEDURE_KW,
                FUNCTION_KW,
                TYPE_KW,
            ],
            &[],
        );
        self.finish_node();
        if self.at(USES_KW) {
            self.parse_uses_clause();
        }
        loop {
            self.in_program_decls = true;
            self.parse_decl_sections();
            self.in_program_decls = false;
            // Main block
            if self.at(BEGIN_KW) {
                self.parse_compound_stmt();
            } else if is_stmt_start(self.current()) {
                // There are statements but no begin
                self.supply("begin");
                self.parse_compound_stmt_without_begin();
            } else if self.at(DOT) && self.nth(1) != EOF {
                // A routine body closed with `end.` by mistake: leave it to E0407
            } else if self.at(DOT) || self.at_eof() {
                self.supply("begin");
            } else {
                // A token that can start neither a declaration nor a statement: skip to a synchronizing token
                // and resume from the declaration part ("supply or skip" in `grammar.md` chapter 3)
                let before = self.pos;
                let tok = self.current_tok();
                if !self.pending_has_lex_error() {
                    let msg = format!("expected `begin`, found {}", self.found_text(tok));
                    self.error_at(Code::E(400), msg, tok.range);
                }
                self.skip_until(Some(SEMICOLON), &[]);
                if self.pos == before {
                    // Progress guarantee: a synchronizing token that cannot be consumed in this context (`end`, `until`, `else`)
                    self.start_node(ERROR_NODE);
                    self.bump();
                    self.finish_node();
                }
                continue;
            }
            break;
        }
        self.parse_final_dot("program");
        self.bump_eof();
        self.finish_node();
    }

    /// The final `.` after the last `end` of a program or unit, and anything after it (E0406, E0407).
    fn parse_final_dot(&mut self, what: &str) {
        if self.at(DOT) {
            self.bump();
        } else if self.at(SEMICOLON) && self.nth(1) == EOF {
            let tok = self.current_tok();
            let mut d = Diagnostic::error(
                Code::E(406),
                "expected `.` after the final `end`, found `;`",
                Stage::Parser,
            )
            .with_primary(self.span(TextRange::empty(self.last_end.into())), "");
            d = d.with_secondary(self.span(tok.range), "found here");
            d = d.with_fix(Fix::safe(
                "replace `;` with `.`",
                vec![TextEdit::replace(self.file, tok.range, ".")],
            ));
            self.push_diag(d);
            self.start_node(ERROR_NODE);
            self.bump();
            self.finish_node();
        } else {
            if !self.pending_has_lex_error() {
                let at = self.last_end;
                let mut d = Diagnostic::error(
                    Code::E(406),
                    "missing `.` after the final `end`",
                    Stage::Parser,
                )
                .with_primary(self.span(TextRange::empty(at.into())), "");
                let tok = self.current_tok();
                if tok.kind != EOF {
                    d = d.with_secondary(self.span(tok.range), "found here");
                }
                d = d.with_fix(Fix::safe(
                    "insert `.`",
                    vec![TextEdit::insert(self.file, at.into(), ".")],
                ));
                self.push_diag(d);
            }
        }
        if !self.at_eof() {
            let tok = self.current_tok();
            self.error_at(
                Code::E(407),
                format!("unexpected content after the end of the {what}"),
                tok.range,
            )
            .notes
            .push(format!(
                "a {what} ends at the first `end.`; routines and blocks end with `end;`"
            ));
            self.start_node(ERROR_NODE);
            while !self.at_eof() {
                self.bump();
            }
            self.finish_node();
        }
    }

    // ---- Unit (`docs/spec/units.md` chapter 1) ----

    fn parse_unit(&mut self) {
        self.start_node(UNIT);
        self.start_node(UNIT_HEADER);
        self.bump(); // unit
        if self.at(IDENT) {
            self.parse_qualified_name();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        // Hint directives of the unit (`platform`, `deprecated`, `experimental`, `library`)
        let mut seen = Vec::new();
        while let Some(kind) = self.hint_kind_at(0) {
            self.hint_directive(ROUTINE_DIRECTIVE, kind, &mut seen);
        }
        self.expect(SEMICOLON, &[INTERFACE_KW, IMPLEMENTATION_KW], &[]);
        self.finish_node(); // UNIT_HEADER
        // interface
        if self.at(INTERFACE_KW) {
            self.start_node(INTERFACE_SECTION);
            self.bump();
            if self.at(USES_KW) {
                self.parse_uses_clause();
            }
            self.parse_interface_decls();
            self.finish_node();
        } else {
            self.supply_diag(
                Code::E(400),
                format!(
                    "expected `interface`, found {}",
                    self.found_text(self.current_tok())
                ),
                None,
            );
        }
        // implementation
        if self.at(IMPLEMENTATION_KW) {
            self.start_node(IMPLEMENTATION_SECTION);
            self.bump();
            if self.at(USES_KW) {
                self.parse_uses_clause();
            }
            loop {
                self.parse_decl_sections();
                if matches!(
                    self.current(),
                    INITIALIZATION_KW | FINALIZATION_KW | BEGIN_KW | END_KW | DOT
                ) || self.at_eof()
                {
                    break;
                }
                // A token that can start no declaration: skip to a synchronizing token
                let before = self.pos;
                let tok = self.current_tok();
                if !self.pending_has_lex_error() {
                    let msg = format!("expected a declaration, found {}", self.found_text(tok));
                    self.error_at(Code::E(400), msg, tok.range);
                }
                self.skip_until(Some(SEMICOLON), &[]);
                if self.pos == before {
                    self.start_node(ERROR_NODE);
                    self.bump();
                    self.finish_node();
                }
            }
            self.finish_node();
        } else {
            self.supply_diag(
                Code::E(400),
                format!(
                    "expected `implementation`, found {}",
                    self.found_text(self.current_tok())
                ),
                None,
            );
        }
        // initialization / finalization (`<init>` / `<fini>`; `docs/spec/units.md` 5.1)
        match self.current() {
            INITIALIZATION_KW => {
                self.parse_unit_init_section(INIT_SECTION);
                if self.at(FINALIZATION_KW) {
                    self.parse_unit_init_section(FINAL_SECTION);
                }
            }
            FINALIZATION_KW => self.parse_unit_init_section(FINAL_SECTION),
            BEGIN_KW => self.parse_unit_init_section(INIT_SECTION),
            _ => {}
        }
        // end .
        if self.at(END_KW) {
            self.bump();
        } else {
            self.supply_diag(
                Code::E(400),
                format!(
                    "expected `end`, found {}",
                    self.found_text(self.current_tok())
                ),
                Some("end"),
            );
        }
        self.parse_final_dot("unit");
        self.bump_eof();
        self.finish_node();
    }

    /// `initialization` / `finalization` / `begin` (the old form) and its statements up to the
    /// next section or the final `end` (`docs/spec/units.md` chapter 1).
    fn parse_unit_init_section(&mut self, kind: SyntaxKind) {
        self.start_node(kind);
        let tok = self.current_tok();
        if tok.kind == BEGIN_KW {
            // W0020: the old form `begin … end.` means `initialization`
            let d = Diagnostic::warning(
                Code::W(20),
                "use `initialization` instead of `begin`",
                Stage::Parser,
            )
            .with_primary(self.span(tok.range), "")
            .with_fix(Fix::safe(
                "replace `begin` with `initialization`",
                vec![TextEdit::replace(self.file, tok.range, "initialization")],
            ));
            self.push_diag(d);
        }
        self.bump();
        self.parse_stmt_list_in(END_KW, &[FINALIZATION_KW]);
        self.finish_node();
    }

    /// The declarations of the `interface` section: sections and routine headings.
    fn parse_interface_decls(&mut self) {
        loop {
            match self.current() {
                CONST_KW => self.parse_const_section(),
                VAR_KW => self.parse_var_section(),
                TYPE_KW => self.parse_type_section(),
                RESOURCESTRING_KW => self.parse_resourcestring_section(),
                USES_KW => self.parse_uses_clause(),
                PROCEDURE_KW | FUNCTION_KW => self.parse_routine_heading_decl(),
                L_BRACK if self.at_attributed_routine() => {
                    self.parse_leading_attributes();
                    self.parse_routine_heading_decl();
                }
                L_BRACK => self.attributes_not_allowed_here(),
                LABEL_KW | THREADVAR_KW | EXPORTS_KW => self.skip_unsupported_section(),
                IMPLEMENTATION_KW | INITIALIZATION_KW | FINALIZATION_KW | END_KW | DOT | EOF => {
                    break;
                }
                _ => {
                    let before = self.pos;
                    let tok = self.current_tok();
                    if !self.pending_has_lex_error() {
                        let msg = format!("expected a declaration, found {}", self.found_text(tok));
                        self.error_at(Code::E(400), msg, tok.range);
                    }
                    self.skip_until(Some(SEMICOLON), &[IMPLEMENTATION_KW]);
                    if self.pos == before {
                        self.start_node(ERROR_NODE);
                        self.bump();
                        self.finish_node();
                    }
                }
            }
        }
    }

    fn parse_ident_list_plain(&mut self) {
        if self.at(IDENT) {
            self.start_node(IDENT_LIST);
            self.bump();
            while self.at(COMMA) {
                self.bump();
                if self.at(IDENT) {
                    self.bump();
                } else {
                    self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                    break;
                }
            }
            self.finish_node();
        }
    }

    // ---- Script ----

    fn parse_script(&mut self) {
        self.start_node(SCRIPT);
        if self.at(USES_KW) {
            self.parse_uses_clause();
        }
        loop {
            let cur = self.current();
            match cur {
                EOF => break,
                SEMICOLON => {
                    self.bump();
                }
                DOT => {
                    let tok = self.current_tok();
                    let trailing_only = self.nth(1) == EOF;
                    let mut d = Diagnostic::error(Code::E(407), "a script does not end with `.`", Stage::Parser)
                        .with_primary(self.span(tok.range), "")
                        .with_note("start the file with `program` and end it with `end.`, or write nothing after the last statement of a script");
                    if trailing_only {
                        let range = crate::diagnostics::deletion_range(self.bytes, tok.range);
                        d = d.with_fix(Fix::safe(
                            "remove `.`",
                            vec![TextEdit::delete(self.file, range)],
                        ));
                    }
                    self.push_diag(d);
                    self.start_node(ERROR_NODE);
                    self.bump();
                    self.finish_node();
                }
                USES_KW => {
                    self.parse_uses_clause();
                }
                CONST_KW => self.parse_const_section(),
                VAR_KW if self.script_var_is_section() => self.parse_var_section(),
                // The body of a constructor or destructor (`docs/spec/objects.md` chapter 1)
                PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW => {
                    self.parse_routine_decl(true)
                }
                // The body of a class method (`class function TFoo.Make: TFoo;`)
                CLASS_KW if self.at_class_routine() => self.parse_routine_decl(true),
                L_BRACK if self.at_attributed_routine() => {
                    self.parse_leading_attributes();
                    self.parse_routine_decl(true);
                }
                TYPE_KW => self.parse_type_section_in(true),
                RESOURCESTRING_KW => self.parse_resourcestring_section(),
                LABEL_KW | THREADVAR_KW | EXPORTS_KW => self.skip_unsupported_section(),
                _ => {
                    let before = self.pos;
                    self.parse_statement_or_recover(true);
                    // Item separator
                    if self.at(SEMICOLON) {
                        self.bump();
                    } else if self.at_eof() || self.at(DOT) {
                    } else if is_stmt_start(self.current())
                        || is_decl_start(self.current())
                        || self.at(USES_KW)
                    {
                        self.supply(";");
                    } else if self.pos == before {
                        // Progress guarantee
                        self.unexpected_token_progress();
                    } else {
                        let tok = self.current_tok();
                        if !self.pending_has_lex_error() {
                            let msg = format!("expected `;`, found {}", self.found_text(tok));
                            self.error_at(Code::E(400), msg, tok.range);
                        }
                        self.skip_until(Some(SEMICOLON), &[]);
                    }
                }
            }
        }
        self.bump_eof();
        self.finish_node();
    }

    /// Whether a `var` at the top level of a script is a `VarSection` (1.1).
    fn script_var_is_section(&self) -> bool {
        // var A, B := ... / var A, B : TypeRef := ... / var A, B ; is an InlineVarDecl (after the
        // attributes, if any), with one name or more
        let mut kinds = self.tokens[self.index_of_nth(self.attributes_end(1))..]
            .iter()
            .map(|t| t.kind)
            .filter(|k| !k.is_skipped_by_parser());
        if kinds.next() != Some(IDENT) {
            return true;
        }
        loop {
            match kinds.next() {
                Some(COMMA) if kinds.next() == Some(IDENT) => {}
                Some(ASSIGN | SEMICOLON) => return false,
                // Whether `:=` appears before `;`
                Some(COLON) => {
                    let end = kinds
                        .take(64)
                        .find(|k| matches!(k, ASSIGN | SEMICOLON | EOF));
                    return end != Some(ASSIGN);
                }
                _ => return true,
            }
        }
    }

    /// Puts one token that cannot start a statement into an `ERROR` node and advances (progress guarantee).
    fn unexpected_token_progress(&mut self) {
        let tok = self.current_tok();
        if tok.kind == EOF {
            return;
        }
        if !self.pending_has_lex_error() {
            self.error_at(Code::E(402), "expected a statement", tok.range);
        }
        self.start_node(ERROR_NODE);
        self.bump();
        self.finish_node();
    }

    // ---- uses ----

    fn parse_uses_clause(&mut self) {
        self.start_node(USES_CLAUSE);
        self.bump(); // uses
        loop {
            if self.at(IDENT) {
                self.start_node(USES_ITEM);
                self.parse_qualified_name();
                if self.at(DOT) && matches!(self.nth(1), SEMICOLON | COMMA | AS_KW | IN_KW | EOF) {
                    // `uses System.;`: no identifier after `.` (E0405)
                    self.bump();
                    self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                }
                if self.at(AS_KW) {
                    self.bump();
                    if self.at(IDENT) {
                        self.bump();
                    } else {
                        self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                    }
                } else if self.at(IN_KW) {
                    let in_tok = self.current_tok();
                    self.bump();
                    let mut end = in_tok.end();
                    if self.at(STRING_LIT) {
                        end = self.current_tok().end();
                        self.bump();
                    } else {
                        self.supply_diag(Code::E(403), "expected an expression".into(), None);
                    }
                    let text = &self.bytes[in_tok.start() as usize..end as usize];
                    let shown = String::from_utf8_lossy(text).into_owned();
                    // Also remove the preceding whitespace
                    let mut del_start = in_tok.start() as usize;
                    while del_start > 0 && matches!(self.bytes[del_start - 1], b' ' | b'\t') {
                        del_start -= 1;
                    }
                    let d = Diagnostic::warning(
                        Code::W(6),
                        format!("`{shown}` is ignored"),
                        Stage::Parser,
                    )
                    .with_primary(
                        self.span(TextRange::new(in_tok.start().into(), end.into())),
                        "",
                    )
                    .with_fix(Fix::safe(
                        format!("remove `{shown}`"),
                        vec![TextEdit::delete(
                            self.file,
                            TextRange::new((del_start as u32).into(), end.into()),
                        )],
                    ));
                    self.push_diag(d);
                }
                self.finish_node();
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                if !self.at(COMMA) && !self.at(SEMICOLON) {
                    break;
                }
            }
            if self.at(COMMA) {
                self.bump();
                continue;
            }
            break;
        }
        self.expect(
            SEMICOLON,
            &[
                BEGIN_KW,
                CONST_KW,
                VAR_KW,
                PROCEDURE_KW,
                FUNCTION_KW,
                TYPE_KW,
                IDENT,
            ],
            &[],
        );
        self.finish_node();
    }

    fn parse_qualified_name(&mut self) {
        self.parse_qualified_name_in(None);
    }

    /// `GenericName = IDENT [TypeParams] {"." IDENT [TypeParams]}`: the name in a routine or
    /// method heading (`docs/spec/generics.md` 1.2). `ends` are the tokens ending the heading.
    fn parse_generic_name(&mut self, ends: &[SyntaxKind]) {
        self.parse_qualified_name_in(Some(ends));
    }

    /// A `QualifiedName`; with `generic`, type parameters may follow each part (the tokens
    /// ending the declaration, for a missing `>`).
    fn parse_qualified_name_in(&mut self, generic: Option<&[SyntaxKind]>) {
        self.start_node(QUALIFIED_NAME);
        self.bump(); // IDENT
        loop {
            if let Some(ends) = generic
                && self.at(LT)
            {
                self.parse_type_params(ends);
            }
            if !(self.at(DOT) && self.nth(1) == IDENT) {
                break;
            }
            self.bump();
            self.bump();
        }
        if self.at(DOT) && !matches!(self.nth(1), EOF) && self.nth(1) != IDENT && !self.at_eof() {
            // No identifier after `.`: to tell it apart from the `.` ending a `program`, leave it alone if EOF/trivia follows
            let next = self.nth(1);
            if !is_sync(next) && next != R_PAREN {
                self.bump();
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
            }
        }
        self.finish_node();
    }

    /// The name of a `class operator`: `In` (a reserved word) is read as an identifier there,
    /// also after the type's name in an implementation heading (`docs/spec/objects.md` 11.2).
    fn parse_operator_name(&mut self) {
        self.start_node(QUALIFIED_NAME);
        self.bump_name_or_in();
        loop {
            // `class operator TVec<T>.Add(…)` (`docs/spec/generics.md` 1.2)
            if self.at(LT) {
                self.parse_type_params(&[L_PAREN, COLON, SEMICOLON]);
            }
            if !(self.at(DOT) && matches!(self.nth(1), IDENT | IN_KW)) {
                break;
            }
            self.bump();
            self.bump_name_or_in();
        }
        self.finish_node();
    }

    /// `TypeParams = "<" TypeParamGroup {";" TypeParamGroup} ">"` (`docs/spec/generics.md` 1.1,
    /// 1.6), at `<`. `ends` are the tokens ending the declaration, where a missing `>` is
    /// supplied.
    fn parse_type_params(&mut self, ends: &[SyntaxKind]) {
        self.start_node(TYPE_PARAMS);
        self.bump(); // <
        loop {
            self.parse_type_param_group(ends);
            // `;` separates the groups when a type parameter's name follows it
            if self.at(SEMICOLON)
                && self.nth(1) == IDENT
                && matches!(self.nth(2), COMMA | COLON | SEMICOLON | GT | GE)
            {
                self.bump();
                continue;
            }
            break;
        }
        self.expect_closing_gt(ends);
        self.finish_node();
    }

    /// `TypeParamGroup = IdentList [":" Constraint {"," Constraint}]`.
    fn parse_type_param_group(&mut self, ends: &[SyntaxKind]) {
        self.start_node(TYPE_PARAM_GROUP);
        if self.at(IDENT) {
            self.parse_ident_list_plain();
        } else {
            self.supply_diag(Code::E(400), "expected a type parameter name".into(), None);
            self.skip_in_type_params(ends);
        }
        if self.at(COLON) {
            self.bump();
            self.parse_constraint(ends);
            while self.at(COMMA) {
                self.bump();
                self.parse_constraint(ends);
            }
        }
        self.finish_node();
    }

    /// `Constraint = "class" | "record" | "constructor" | TypeRef`. Anything else is E0400,
    /// skipped to the next `,` / `;` / `>` (`docs/spec/generics.md` 1.6).
    fn parse_constraint(&mut self, ends: &[SyntaxKind]) {
        match self.current() {
            CLASS_KW | RECORD_KW | CONSTRUCTOR_KW => {
                self.start_node(CONSTRAINT);
                self.bump();
                self.finish_node();
            }
            IDENT => {
                self.start_node(CONSTRAINT);
                self.parse_type_ref(&[COMMA, SEMICOLON, GT]);
                self.finish_node();
            }
            _ => {
                self.supply_diag(Code::E(400), "expected a constraint".into(), None);
                self.skip_in_type_params(ends);
            }
        }
    }

    /// Skips to the next `,` / `;` / `:` / `>` of the type parameters, the end of the
    /// declaration or a synchronizing token (an `ERROR` node).
    fn skip_in_type_params(&mut self, ends: &[SyntaxKind]) {
        let stops = |c: SyntaxKind| {
            matches!(c, COMMA | SEMICOLON | COLON | GT | GE) || ends.contains(&c) || is_sync(c)
        };
        if !stops(self.current()) {
            self.start_node(ERROR_NODE);
            while !stops(self.current()) {
                self.bump();
            }
            self.finish_node();
        }
    }

    /// The `>` closing type parameters or type arguments. A `>=` there is read as `>` and `=`
    /// (`const C: TArray<Integer>= nil;`; `docs/spec/generics.md` 1.3). A missing `>` is
    /// supplied before the end of the declaration (`ends`) or a synchronizing token (1.6).
    fn expect_closing_gt(&mut self, ends: &[SyntaxKind]) -> bool {
        if self.at(GE) {
            self.split_ge();
        }
        self.expect(GT, ends, &[])
    }

    /// Whether the `n`-th token is a `<` whose matching `>` is followed by `=` (or is a `>=`): the
    /// type parameters of a generic type's declaration (`TPair<K, V> =`; `docs/spec/generics.md`
    /// 1.1), which continue a `type` section.
    fn type_params_then_eq(&self, n: usize) -> bool {
        if self.nth(n) != LT {
            return false;
        }
        let mut depth = 0i32;
        let mut k = n;
        loop {
            match self.nth(k) {
                LT => depth += 1,
                GT => {
                    depth -= 1;
                    if depth == 0 {
                        return self.nth(k + 1) == EQ;
                    }
                }
                GE => return depth == 1,
                IDENT | COMMA | SEMICOLON | COLON | DOT | CLASS_KW | RECORD_KW | CONSTRUCTOR_KW
                | STRING_KW => {}
                _ => return false,
            }
            k += 1;
        }
    }

    /// Whether the name at the current `IDENT` of a heading is qualified (`TFoo.Bar`,
    /// `TFoo<T>.Bar`): a `.` follows the name, after the type parameters if any.
    fn heading_name_is_qualified(&self) -> bool {
        if self.nth(1) != LT {
            return self.nth(1) == DOT;
        }
        let mut depth = 0i32;
        let mut k = 1;
        loop {
            match self.nth(k) {
                LT => depth += 1,
                GT | GE => {
                    depth -= 1;
                    if depth == 0 {
                        return self.nth(k + 1) == DOT;
                    }
                }
                IDENT | COMMA | SEMICOLON | COLON | DOT | CLASS_KW | RECORD_KW | CONSTRUCTOR_KW
                | STRING_KW => {}
                _ => return false,
            }
            k += 1;
        }
    }

    fn bump_name_or_in(&mut self) {
        if self.at(IN_KW) {
            self.bump_as(IDENT);
        } else {
            self.bump();
        }
    }

    // ---- Declarations ----

    fn parse_decl_sections(&mut self) {
        loop {
            match self.current() {
                CONST_KW => self.parse_const_section(),
                VAR_KW => self.parse_var_section(),
                PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW => {
                    self.parse_routine_decl(false)
                }
                // The body of a class method (`docs/spec/objects.md` chapter 1)
                CLASS_KW if self.at_class_routine() => self.parse_routine_decl(false),
                L_BRACK if self.at_attributed_routine() => {
                    self.parse_leading_attributes();
                    self.parse_routine_decl(false);
                }
                // Attributes before anything else at the start of an item (E3401;
                // `docs/spec/attributes.md` 1.3)
                L_BRACK => self.attributes_not_allowed_here(),
                USES_KW => self.parse_uses_clause(),
                TYPE_KW => self.parse_type_section(),
                RESOURCESTRING_KW => self.parse_resourcestring_section(),
                LABEL_KW | THREADVAR_KW | EXPORTS_KW => self.skip_unsupported_section(),
                _ => break,
            }
        }
    }

    fn parse_const_section(&mut self) {
        self.parse_const_like_section(CONST_SECTION);
    }

    /// `resourcestring ConstDecl {ConstDecl}` (1.3). Inside a routine body the section is read
    /// as usual and E0416 is reported at `resourcestring`.
    fn parse_resourcestring_section(&mut self) {
        if self.routine_depth > 0 {
            let tok = self.current_tok();
            self.error_at(
                Code::E(416),
                "`resourcestring` is not allowed inside a routine",
                tok.range,
            )
            .notes
            .push("move the `resourcestring` section outside the routine".into());
        }
        self.parse_const_like_section(RESOURCESTRING_SECTION);
    }

    /// A `const` or `resourcestring` section: the reserved word followed by `ConstDecl`s.
    fn parse_const_like_section(&mut self, kind: SyntaxKind) {
        self.start_node(kind);
        self.bump(); // const / resourcestring
        let resource = kind == RESOURCESTRING_SECTION;
        let mut first = true;
        loop {
            // Attributes before a declaration are skipped to decide whether one follows; they are
            // read into the declaration and refused by the analysis (`docs/spec/attributes.md` 1.3)
            let k = self.attributes_end(0);
            if (self.nth(k) == IDENT && (first || matches!(self.nth(k + 1), COLON | EQ)))
                || matches!(self.nth(k), COLON | EQ)
            {
                // A declaration with no identifier starting with `:` / `=` (`const = 1;`) reports E0405 and reads on
                self.parse_const_decl(resource);
            } else if first {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                break;
            } else {
                break;
            }
            first = false;
        }
        self.finish_node();
    }

    fn parse_const_decl(&mut self, resource: bool) {
        self.parse_leading_attributes();
        let after_lex_error = self.pending_has_lex_error();
        self.start_decl(CONST_DECL);
        if self.at(IDENT) {
            self.bump();
        } else if !after_lex_error {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        let typed = self.at(COLON);
        if typed {
            let colon = self.current_tok().range;
            self.bump();
            let type_start = self.current_tok().range.start();
            self.parse_type_spec(&[EQ, SEMICOLON], TypeCtx::Decl);
            if resource {
                self.resourcestring_type_error(colon, type_start);
            }
        }
        if self.expect(EQ, &[], &[])
            || can_start_expr(self.current())
            || self.pending_has_lex_error()
        {
            self.parse_init_value(typed);
        }
        self.hint_directives();
        self.expect(SEMICOLON, &[IDENT, BEGIN_KW], &[]);
        self.finish_node();
    }

    /// E0417: a type written on a `resourcestring` declaration (1.3). `colon` is the `:` before the type and
    /// `type_start` the start of the type, which was just read. The fix removes `:` and the type; it is `safe` only when the type is `string` (removing another
    /// type may reveal a type error in the value).
    fn resourcestring_type_error(&mut self, colon: TextRange, type_start: TextSize) {
        let end = TextSize::from(self.last_end);
        if end <= type_start {
            // No type was read (E0404 has been reported)
            return;
        }
        let type_range = TextRange::new(type_start, end);
        let is_string =
            self.bytes[usize::from(type_start)..usize::from(end)].eq_ignore_ascii_case(b"string");
        let edit = TextEdit::delete(
            self.file,
            crate::diagnostics::deletion_range(self.bytes, TextRange::new(colon.start(), end)),
        );
        let fix = if is_string {
            Fix::safe("remove the type", vec![edit])
        } else {
            Fix::suggestion("remove the type", vec![edit])
        };
        let d = Diagnostic::error(
            Code::E(417),
            "a `resourcestring` cannot have a type",
            Stage::Parser,
        )
        .with_primary(self.span(type_range), "")
        .with_note("a `resourcestring` is always of type `string`")
        .with_fix(fix);
        self.push_diag(d);
    }

    /// The value of a declaration. After a written type, a parenthesized list is a constant shape
    /// (`(1, 2)`, `(X: 1; Y: 2)`; `docs/spec/types.md` chapter 4); otherwise an expression.
    fn parse_init_value(&mut self, typed: bool) {
        if typed && self.at(L_PAREN) {
            match self.paren_shape() {
                Some(true) => return self.parse_record_const(),
                Some(false) => return self.parse_array_const(),
                None => {}
            }
        }
        self.parse_expr_or_missing(&[]);
    }

    /// Looks ahead from `(`: `Some(true)` for a record shape (`(IDENT :`), `Some(false)` for an
    /// array shape (a `,` at the top level), `None` for a parenthesized expression.
    fn paren_shape(&self) -> Option<bool> {
        if self.nth(1) == IDENT && self.nth(2) == COLON {
            return Some(true);
        }
        let mut depth = 0i32;
        let mut i = 0;
        loop {
            match self.nth(i) {
                L_PAREN | L_BRACK => depth += 1,
                R_PAREN | R_BRACK => {
                    depth -= 1;
                    if depth == 0 {
                        return None;
                    }
                }
                COMMA if depth == 1 => return Some(false),
                // A nested record shape has `;` inside its own parentheses
                SEMICOLON if depth > 1 => {}
                EOF => return None,
                c if is_sync(c) => return None,
                _ => {}
            }
            i += 1;
        }
    }

    /// `"(" FieldConst {";" FieldConst} [";"] ")"` with `FieldConst = IDENT ":" Value`.
    fn parse_record_const(&mut self) {
        self.start_node(RECORD_CONST);
        self.bump(); // (
        while self.at(IDENT) {
            self.start_node(FIELD_CONST);
            self.bump();
            self.expect(COLON, &[], &[R_PAREN, SEMICOLON]);
            self.parse_init_value(true);
            self.finish_node();
            if self.at(SEMICOLON) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(R_PAREN, &[], &[R_PAREN, SEMICOLON]);
        self.finish_node();
    }

    /// `"(" Value {"," Value} ")"`.
    fn parse_array_const(&mut self) {
        self.start_node(ARRAY_CONST);
        self.bump(); // (
        loop {
            self.parse_init_value(true);
            if self.at(COMMA) {
                self.bump();
                continue;
            }
            break;
        }
        self.expect(R_PAREN, &[], &[R_PAREN, SEMICOLON]);
        self.finish_node();
    }

    fn parse_var_section(&mut self) {
        self.start_node(VAR_SECTION);
        self.bump(); // var
        let mut first = true;
        loop {
            // Attributes before a declaration are skipped to decide whether one follows
            // (`docs/spec/attributes.md` 1.3)
            let k = self.attributes_end(0);
            if (self.nth(k) == IDENT && (first || matches!(self.nth(k + 1), COMMA | COLON)))
                || matches!(self.nth(k), COLON | COMMA)
            {
                // A declaration with no identifier starting with `:` / `,` (`var : Integer;`) reports E0405 and reads on
                self.parse_var_decl();
            } else if first {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                break;
            } else {
                break;
            }
            first = false;
        }
        self.finish_node();
    }

    fn parse_var_decl(&mut self) {
        // When supplying an identifier right after a lexical `ERROR` token (`éa: Integer;`), no diagnostic is issued (chapter 3)
        let after_lex_error = self.pending_has_lex_error();
        self.parse_leading_attributes();
        self.start_decl(VAR_DECL);
        self.start_node(IDENT_LIST);
        let count = self.parse_names(!after_lex_error);
        self.finish_node();
        let had_colon = self.expect(COLON, &[IDENT, STRING_KW], &[]);
        if had_colon || self.at(IDENT) || self.at(STRING_KW) {
            self.parse_type_spec(&[EQ, SEMICOLON], TypeCtx::Decl);
        }
        if self.at(EQ) {
            let eq = self.current_tok();
            self.bump();
            self.parse_init_value(had_colon);
            if count > 1 {
                self.several_names_with_init(eq);
            }
        } else if self.at_ident("absolute") {
            let abs = self.current_tok();
            self.bump_as(ABSOLUTE_KW);
            let expr_start = self.current_tok().range.start();
            self.parse_expr_or_missing(&[]);
            let expr_range = TextRange::new(expr_start, self.last_end.into());
            let d = Diagnostic::error(
                Code::E(3005),
                "`absolute` is not supported in Puy",
                Stage::Parser,
            )
            .with_primary(self.span(abs.range), "")
            .with_secondary(self.span(expr_range), "")
            .with_note("use an explicit conversion function instead");
            self.push_diag(d);
        }
        self.hint_directives();
        self.expect(SEMICOLON, &[IDENT, BEGIN_KW], &[]);
        self.finish_node();
    }

    /// The names of a variable declaration separated by `,`, and how many there are.
    /// `report_first`: whether a missing first name is an E0405.
    fn parse_names(&mut self, report_first: bool) -> usize {
        if self.at(IDENT) {
            self.bump();
        } else if report_first {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        let mut count = 1;
        while self.at(COMMA) {
            self.bump();
            if self.at(IDENT) {
                self.bump();
                count += 1;
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                break;
            }
        }
        count
    }

    /// E0409 at the initial value just read, from its `=` / `:=` (`token`).
    fn several_names_with_init(&mut self, token: Token) {
        let range = TextRange::new(token.range.start(), self.last_end.into());
        self.error_at(
            Code::E(409),
            "only one variable can be declared with an initial value",
            range,
        );
    }

    /// `TypeSpec` (`docs/spec/types.md` chapter 1): a type name, or in a declaration an anonymous
    /// `record` / `array` type. `stop` is the token ending this declaration (the skip target).
    fn parse_type_spec(&mut self, stop: &[SyntaxKind], ctx: TypeCtx) {
        let cur = self.current();
        let ordinal = if ctx == TypeCtx::NameOnly {
            None
        } else {
            self.ordinal_type_kind()
        };
        let anonymous =
            matches!(cur, RECORD_KW | ARRAY_KW | PACKED_KW | SET_KW) || ordinal.is_some();
        // A procedural, method reference or anonymous method type (`docs/spec/objects.md` 9.1)
        let reference = self.at_ident("reference") && self.nth(1) == TO_KW;
        if matches!(cur, PROCEDURE_KW | FUNCTION_KW) || reference {
            if ctx == TypeCtx::Decl {
                return self.parse_proc_or_ref_type(stop);
            }
            let tok = self.current_tok();
            let what = match ctx {
                TypeCtx::Param => "a parameter type must be a type name",
                TypeCtx::Return => "a return type must be a type name",
                _ => "expected a type name",
            };
            self.error_at(Code::E(404), what, tok.range)
                .notes
                .push("declare the type in a `type` section and use its name".into());
            self.start_node(ERROR_NODE);
            self.parse_proc_or_ref_type(stop);
            self.finish_node();
            return;
        }
        match ctx {
            TypeCtx::Decl if cur == SET_KW => return self.parse_set_type(stop),
            TypeCtx::Decl if ordinal == Some(ENUM_TYPE) => return self.parse_enum_type(),
            TypeCtx::Decl if ordinal == Some(SUBRANGE_TYPE) => {
                return self.parse_subrange_type(stop);
            }
            TypeCtx::Decl if anonymous => return self.parse_structured_type(stop),
            TypeCtx::Param
                if cur == ARRAY_KW && self.nth(1) == OF_KW && self.nth(2) == CONST_KW =>
            {
                // `array of const` declared by the user: an open array of `TValue`
                // (`docs/spec/rtti.md` 4.1)
                self.start_node(ARRAY_TYPE);
                for _ in 0..3 {
                    self.bump();
                }
                self.finish_node();
                return;
            }
            TypeCtx::Param if cur == ARRAY_KW && self.nth(1) == OF_KW => {
                // An open array parameter (`docs/spec/types.md` 2.4)
                return self.parse_structured_type(stop);
            }
            TypeCtx::Param | TypeCtx::Return
                if anonymous || matches!(cur, CLASS_KW | INTERFACE_KW) =>
            {
                let tok = self.current_tok();
                let what = if ctx == TypeCtx::Param {
                    "a parameter type must be a type name"
                } else {
                    "a return type must be a type name"
                };
                self.error_at(Code::E(404), what, tok.range)
                    .notes
                    .push("declare the type in a `type` section and use its name".into());
                if anonymous {
                    return self.skip_type(stop);
                }
                return self.skip_anonymous_class(stop);
            }
            _ => {}
        }
        self.parse_type_ref(stop);
    }

    /// Whether the type at the current token is an enumeration type (`ENUM_TYPE`) or a subrange
    /// type (`SUBRANGE_TYPE`; `docs/spec/types.md` 8.2): a `(` whose matching `)` is followed by
    /// `..` starts a subrange, any other `(` an enumeration; a literal or a sign starts a
    /// subrange; a name is a subrange when a `..` follows it (or the expression it starts).
    fn ordinal_type_kind(&self) -> Option<SyntaxKind> {
        match self.current() {
            L_PAREN => {
                let mut depth = 0i32;
                let mut k = 0;
                loop {
                    match self.nth(k) {
                        L_PAREN | L_BRACK => depth += 1,
                        R_PAREN | R_BRACK => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        EOF => return Some(ENUM_TYPE),
                        c if is_sync(c) => return Some(ENUM_TYPE),
                        _ => {}
                    }
                    k += 1;
                }
                if self.nth(k + 1) == DOTDOT {
                    Some(SUBRANGE_TYPE)
                } else {
                    Some(ENUM_TYPE)
                }
            }
            INT_LIT | STRING_LIT | MINUS | PLUS => Some(SUBRANGE_TYPE),
            IDENT if !(self.current_lower() == "tarray" && self.nth(1) == LT) => {
                let mut depth = 0i32;
                let mut k = 0;
                loop {
                    match self.nth(k) {
                        DOTDOT if depth == 0 => return Some(SUBRANGE_TYPE),
                        L_PAREN | L_BRACK => depth += 1,
                        R_PAREN | R_BRACK => {
                            depth -= 1;
                            if depth < 0 {
                                return None;
                            }
                        }
                        EQ | ASSIGN | COMMA | COLON | OF_KW | IN_KW | DO_KW | GT if depth == 0 => {
                            return None;
                        }
                        // `.` qualifies a name here (`TDay.Mon`)
                        DOT => {}
                        EOF => return None,
                        c if is_sync(c) => return None,
                        _ => {}
                    }
                    k += 1;
                }
            }
            _ => None,
        }
    }

    /// `EnumType = "(" EnumValue {"," EnumValue} ")"`, `EnumValue = IDENT ["=" Expr]`.
    fn parse_enum_type(&mut self) {
        self.start_node(ENUM_TYPE);
        self.bump(); // (
        loop {
            if self.at(L_BRACK) {
                // `docs/spec/attributes.md` 1.2
                self.attributes_not_allowed_here();
            }
            if self.at(IDENT) {
                self.start_node(ENUM_VALUE);
                self.bump();
                if self.at(EQ) {
                    self.bump();
                    self.parse_expr_or_missing(&[COMMA, R_PAREN]);
                }
                self.finish_node();
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                break;
            }
            if self.at(COMMA) {
                self.bump();
                continue;
            }
            break;
        }
        self.expect(R_PAREN, &[SEMICOLON], &[R_PAREN]);
        self.finish_node();
    }

    /// `SetType = "set" "of" TypeSpec` (`docs/spec/types.md` 8.3).
    fn parse_set_type(&mut self, stop: &[SyntaxKind]) {
        self.start_node(SET_TYPE);
        self.bump(); // set
        if self.expect(
            OF_KW,
            &[IDENT, STRING_KW, L_PAREN, INT_LIT, STRING_LIT],
            &[],
        ) || matches!(
            self.current(),
            IDENT | STRING_KW | L_PAREN | INT_LIT | STRING_LIT | MINUS | PLUS
        ) {
            self.parse_type_spec(stop, TypeCtx::Decl);
        }
        self.finish_node();
    }

    /// `SubrangeType = Expr ".." Expr`. The bounds are read without the comparison operators, so
    /// that the `=` of a typed constant (`const D: 0..9 = 5`) ends the type.
    fn parse_subrange_type(&mut self, stop: &[SyntaxKind]) {
        self.start_node(SUBRANGE_TYPE);
        let mut sync: Vec<SyntaxKind> = stop.to_vec();
        sync.push(DOTDOT);
        self.parse_bound(&sync);
        if self.expect(DOTDOT, &[], &sync) || can_start_expr(self.current()) {
            self.parse_bound(stop);
        }
        self.finish_node();
    }

    /// A bound of a subrange type: an expression above the comparison operators.
    fn parse_bound(&mut self, extra_sync: &[SyntaxKind]) {
        if can_start_expr(self.current()) && !self.lex_hole_wanted() {
            self.parse_expr(2, extra_sync);
        } else {
            self.parse_expr_or_missing(extra_sync);
        }
    }

    /// Wraps a type that cannot be read here in an `ERROR` node, up to the end of the declaration.
    fn skip_type(&mut self, stop: &[SyntaxKind]) {
        self.start_node(ERROR_NODE);
        let mut depth = 0i32;
        while !self.at_eof() {
            let c = self.current();
            if depth == 0 && (stop.contains(&c) || c == SEMICOLON || c == R_PAREN) {
                break;
            }
            if depth == 0
                && matches!(
                    c,
                    BEGIN_KW | CONST_KW | VAR_KW | PROCEDURE_KW | FUNCTION_KW | TYPE_KW
                )
            {
                break;
            }
            match c {
                RECORD_KW | CLASS_KW | OBJECT_KW | INTERFACE_KW | BEGIN_KW | CASE_KW => depth += 1,
                L_PAREN | L_BRACK => depth += 1,
                R_PAREN | R_BRACK => depth -= 1,
                END_KW => {
                    depth -= 1;
                    if depth < 0 {
                        break;
                    }
                }
                _ => {}
            }
            self.bump();
        }
        self.finish_node();
    }

    /// `RecordType` / `ArrayType`, with an optional `packed` in front (W0016).
    fn parse_structured_type(&mut self, stop: &[SyntaxKind]) {
        let packed = self.at(PACKED_KW).then(|| self.current_tok());
        let kind = if packed.is_some() {
            self.nth(1)
        } else {
            self.current()
        };
        match kind {
            RECORD_KW => {
                self.start_node(RECORD_TYPE);
                if let Some(p) = packed {
                    self.packed_warning(p);
                    self.bump();
                }
                self.parse_record_body(stop);
                self.finish_node();
            }
            ARRAY_KW => {
                self.start_node(ARRAY_TYPE);
                if let Some(p) = packed {
                    self.packed_warning(p);
                    self.bump();
                }
                self.parse_array_body(stop);
                self.finish_node();
            }
            _ => {
                // `packed` before something else: the M1 rule for the rest of the declaration
                self.parse_type_ref(stop);
            }
        }
    }

    /// W0016: `packed` is ignored. The fix removes `packed` and the whitespace after it.
    fn packed_warning(&mut self, tok: Token) {
        let mut end = tok.range.end();
        let rest = &self.bytes[usize::from(end)..];
        let ws = rest
            .iter()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        end += TextSize::from(ws as u32);
        let d = Diagnostic::warning(Code::W(16), "`packed` is ignored", Stage::Parser)
            .with_primary(self.span(tok.range), "")
            .with_note("Puy chooses the memory layout of records and arrays itself")
            .with_fix(Fix::safe(
                "remove `packed`",
                vec![TextEdit::delete(
                    self.file,
                    TextRange::new(tok.range.start(), end),
                )],
            ));
        self.push_diag(d);
    }

    /// `"record" {ClassModifier} ["(" TypeRef {"," TypeRef} ")"] {FieldDecl | ClassMember} "end"`
    /// (`docs/spec/objects.md` chapter 6). The members are children of `RECORD_TYPE`; the
    /// modifiers and the parents are read so that the semantic analysis can reject them (E0744).
    fn parse_record_body(&mut self, stop: &[SyntaxKind]) {
        let record = self.current_tok();
        self.bump(); // record
        self.open_blocks.push((RECORD_KW, record.range));
        // `record abstract` / `record sealed` (E0744), unless the word is a field name
        loop {
            let kind = match self.current_lower().as_str() {
                "abstract" if self.at(IDENT) => ABSTRACT_KW,
                "sealed" if self.at(IDENT) => SEALED_KW,
                _ => break,
            };
            if matches!(self.nth(1), COLON | COMMA) {
                break;
            }
            self.bump_as(kind);
        }
        if self.at(L_PAREN) {
            // `record(TBase)` (E0744)
            self.start_node(CLASS_PARENTS);
            self.bump(); // (
            loop {
                self.parse_type_ref(&[R_PAREN, COMMA, SEMICOLON]);
                if self.at(COMMA) {
                    self.bump();
                    continue;
                }
                break;
            }
            self.expect(R_PAREN, &[SEMICOLON, END_KW, IDENT], &[]);
            self.finish_node();
        }
        loop {
            match self.current() {
                END_KW => {
                    self.bump();
                    break;
                }
                IDENT if self.at_visibility() => self.parse_visibility(),
                IDENT => self.parse_field_decl(),
                L_BRACK => self.parse_attributed_member(),
                CASE_KW => {
                    // A variant part (E3005): up to the `end` of the record
                    let tok = self.current_tok();
                    self.error_at(
                        Code::E(3005),
                        "variant records are not supported in Puy",
                        tok.range,
                    )
                    .notes
                    .push("use inheritance instead".into());
                    self.start_node(ERROR_NODE);
                    let mut depth = 0i32;
                    while !self.at_eof() {
                        match self.current() {
                            L_PAREN | RECORD_KW => depth += 1,
                            R_PAREN => depth -= 1,
                            END_KW if depth > 0 => depth -= 1,
                            END_KW => break,
                            _ => {}
                        }
                        self.bump();
                    }
                    self.finish_node();
                }
                VAR_KW => self.parse_class_var_section(false),
                CONST_KW => self.parse_const_section(),
                TYPE_KW => self.parse_type_section(),
                // Read as in a class, so that the analysis can say a record implements no
                // interface (`docs/spec/objects.md` 7.8)
                PROCEDURE_KW | FUNCTION_KW if self.at_method_resolution() => {
                    self.parse_method_resolution()
                }
                PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW => {
                    self.parse_method_decl()
                }
                PROPERTY_KW => self.parse_property_decl(),
                CLASS_KW => match self.nth(1) {
                    VAR_KW => self.parse_class_var_section(true),
                    PROPERTY_KW => self.parse_property_decl(),
                    PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW => {
                        self.parse_method_decl()
                    }
                    IDENT if self.nth_lower(1) == "operator" => self.parse_method_decl(),
                    _ => {
                        let tok = self.current_tok();
                        self.bump_error_node();
                        let next = self.current_tok();
                        if !self.pending_has_lex_error() {
                            let msg = format!(
                                "expected `procedure`, `function` or `var` after `class`, found {}",
                                self.found_text(next)
                            );
                            self.error_at(Code::E(400), msg, tok.range);
                        }
                    }
                },
                SEMICOLON => {
                    // An empty field declaration (`;;`)
                    self.bump();
                }
                c if c == EOF || stop.contains(&c) || is_sync(c) || c == BEGIN_KW => {
                    // Unclosed record: supply `end`
                    self.supply_diag(
                        Code::E(400),
                        format!(
                            "expected `end`, found {}",
                            self.found_text(self.current_tok())
                        ),
                        Some("end"),
                    );
                    break;
                }
                _ => {
                    let tok = self.current_tok();
                    if !self.pending_has_lex_error() {
                        let msg = format!("expected a field name, found {}", self.found_text(tok));
                        self.error_at(Code::E(405), msg, tok.range);
                    }
                    self.start_node(ERROR_NODE);
                    self.bump();
                    self.finish_node();
                }
            }
        }
        self.open_blocks.pop();
    }

    /// `FieldDecl = IdentList ":" TypeSpec [";"]` (the last `;` before `end` may be omitted).
    fn parse_field_decl(&mut self) {
        self.parse_leading_attributes();
        self.start_decl(FIELD_DECL);
        self.start_node(IDENT_LIST);
        self.bump();
        while self.at(COMMA) {
            self.bump();
            if self.at(IDENT) {
                self.bump();
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                break;
            }
        }
        self.finish_node();
        if self.expect(
            COLON,
            &[IDENT, STRING_KW, RECORD_KW, ARRAY_KW, PACKED_KW],
            &[],
        ) || matches!(
            self.current(),
            IDENT | STRING_KW | RECORD_KW | ARRAY_KW | PACKED_KW
        ) {
            self.parse_type_spec(&[SEMICOLON, END_KW], TypeCtx::Decl);
        }
        self.hint_directives();
        if !self.at(END_KW) {
            self.expect(SEMICOLON, &[IDENT, END_KW, CASE_KW], &[]);
        }
        self.finish_node();
    }

    /// `"array" ["[" IndexRange {"," IndexRange} "]"] "of" TypeSpec`.
    fn parse_array_body(&mut self, stop: &[SyntaxKind]) {
        self.bump(); // array
        if self.at(L_BRACK) {
            self.bump();
            loop {
                self.start_node(INDEX_RANGE);
                self.parse_expr_or_missing(&[DOTDOT, COMMA, R_BRACK]);
                if self.at(DOTDOT) {
                    self.bump();
                    self.parse_expr_or_missing(&[COMMA, R_BRACK]);
                }
                self.finish_node();
                if self.at(COMMA) {
                    self.bump();
                    continue;
                }
                break;
            }
            self.expect(R_BRACK, &[OF_KW], &[R_BRACK]);
        }
        if self.expect(OF_KW, &[IDENT, STRING_KW, RECORD_KW, ARRAY_KW], &[])
            || matches!(
                self.current(),
                IDENT | STRING_KW | RECORD_KW | ARRAY_KW | PACKED_KW
            )
        {
            self.parse_type_spec(stop, TypeCtx::Decl);
        }
    }

    /// `TypeSection = "type" TypeDecl {TypeDecl}`.
    fn parse_type_section(&mut self) {
        self.parse_type_section_in(false);
    }

    /// A `type` section. At the top level of a script a name followed by `<` continues the
    /// section only when its `>` is followed by `=`, as a statement may start with a name with
    /// type arguments (`docs/spec/generics.md` 1.1, 1.4).
    fn parse_type_section_in(&mut self, in_script: bool) {
        self.start_node(TYPE_SECTION);
        self.bump(); // type
        let mut first = true;
        loop {
            let k = self.attributes_end(0);
            let generic = self.nth(k + 1) == LT && (!in_script || self.type_params_then_eq(k + 1));
            if (self.nth(k) == IDENT && (first || self.nth(k + 1) == EQ || generic))
                || self.nth(k) == EQ
            {
                self.parse_type_decl();
            } else if first {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                break;
            } else {
                break;
            }
            first = false;
        }
        self.finish_node();
    }

    /// `TypeDecl = IDENT "=" TypeDef ";"`.
    fn parse_type_decl(&mut self) {
        self.parse_leading_attributes();
        self.start_decl(TYPE_DECL);
        if self.at(IDENT) {
            self.bump();
            if self.at(LT) {
                // A generic type (`docs/spec/generics.md` 1.1)
                self.parse_type_params(&[EQ]);
            }
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        self.expect(EQ, &[IDENT, STRING_KW, RECORD_KW, ARRAY_KW, PACKED_KW], &[]);
        if self.at(TYPE_KW) {
            // `type X = type Y`: a distinct type (`docs/spec/types.md` 1.3)
            self.start_node(DISTINCT_TYPE);
            self.bump();
            self.parse_type_ref(&[SEMICOLON]);
            self.finish_node();
        } else if self.at_helper() {
            self.parse_helper_type();
        } else if self.at(CLASS_KW) && self.nth(1) == OF_KW {
            self.parse_class_ref_type();
        } else if self.at_class_type() {
            self.parse_class_type();
        } else if self.at(INTERFACE_KW) {
            self.parse_interface_type();
        } else {
            self.parse_type_spec(&[SEMICOLON], TypeCtx::Decl);
        }
        self.hint_directives();
        self.expect(SEMICOLON, &[IDENT, BEGIN_KW], &[]);
        self.finish_node();
    }

    /// Whether the type definition is a class type this parser reads (`docs/spec/objects.md`
    /// chapter 1): `class` not followed by `helper` (10.1) or `of` (a class reference type).
    fn at_class_type(&self) -> bool {
        self.at(CLASS_KW) && self.nth(1) != OF_KW && !self.at_class_helper()
    }

    /// Whether the current token starts `class helper` (`docs/spec/objects.md` 10.1).
    fn at_class_helper(&self) -> bool {
        self.at(CLASS_KW) && self.nth(1) == IDENT && self.nth_lower(1) == "helper"
    }

    /// Whether the type definition is a helper (`docs/spec/objects.md` 10.1): `class` or `record`,
    /// then `helper`, then `for` or `(` (after `record`, `helper` followed by `:` or `,` is a field).
    fn at_helper(&self) -> bool {
        matches!(self.current(), CLASS_KW | RECORD_KW)
            && self.nth(1) == IDENT
            && self.nth_lower(1) == "helper"
            && matches!(self.nth(2), FOR_KW | L_PAREN)
    }

    /// `HelperType = ("class" | "record") "helper" ["(" TypeRef ")"] "for" TypeRef [HelperBody]
    /// "end"` (`docs/spec/objects.md` 10.1). There is no forward declaration: a `;` after the
    /// type is E0400 (expected `end`).
    fn parse_helper_type(&mut self) {
        self.start_node(HELPER_TYPE);
        let tok = self.current_tok();
        self.bump(); // class / record
        self.bump_as(HELPER_KW);
        if self.at(L_PAREN) {
            self.start_node(CLASS_PARENTS);
            self.bump(); // (
            self.parse_type_ref(&[R_PAREN, FOR_KW, SEMICOLON]);
            self.expect(R_PAREN, &[FOR_KW, SEMICOLON, END_KW], &[]);
            self.finish_node();
        }
        if self.expect(FOR_KW, &[IDENT, STRING_KW, SEMICOLON, END_KW], &[]) {
            self.parse_type_ref(&[SEMICOLON, END_KW]);
        }
        if self.at(SEMICOLON) {
            // `class helper for TFoo;`: no forward declaration
            self.expect(END_KW, &[], &[]);
            self.finish_node();
            return;
        }
        if !self.enter_type_body(tok) {
            self.finish_node();
            return;
        }
        self.open_blocks.push((tok.kind, tok.range));
        self.parse_class_body(CLASS_BODY);
        self.open_blocks.pop();
        self.class_depth -= 1;
        self.finish_node();
    }

    /// Skips a `class` / `interface` type written where a type name is expected (E0404): up to
    /// its `end` when it has a body, otherwise up to the end of the declaration (`;`, `)` or a
    /// token of `stop` at the same parenthesis depth), as in `class of TFoo` or `class(TFoo)`.
    fn skip_anonymous_class(&mut self, stop: &[SyntaxKind]) {
        let mut k = 1;
        if self.nth(k) == L_PAREN {
            let mut depth = 0i32;
            loop {
                match self.nth(k) {
                    L_PAREN => depth += 1,
                    R_PAREN => depth -= 1,
                    EOF | SEMICOLON | END_KW => break,
                    _ => {}
                }
                k += 1;
                if depth == 0 || k > 64 {
                    break;
                }
            }
        }
        let next = self.nth(k);
        let has_body = self.nth(1) != OF_KW
            && !matches!(next, SEMICOLON | R_PAREN | EOF)
            && (next == END_KW || !stop.contains(&next));
        if has_body {
            return recovery::skip_type_body(self);
        }
        self.start_node(ERROR_NODE);
        self.bump(); // class / interface
        let mut depth = 0i32;
        while !self.at_eof() {
            let c = self.current();
            if depth == 0 && (c == SEMICOLON || c == R_PAREN || stop.contains(&c) || is_sync(c)) {
                break;
            }
            match c {
                L_PAREN => depth += 1,
                R_PAREN => depth -= 1,
                _ => {}
            }
            self.bump();
        }
        self.finish_node();
    }

    /// The spelling (lowercase) of the `n`-th significant token from the current one.
    fn nth_lower(&self, n: usize) -> String {
        let tok = self.tokens[self.index_of_nth(n)];
        self.text_of(tok).to_ascii_lowercase()
    }

    /// `ClassRefType = "class" "of" TypeRef`.
    fn parse_class_ref_type(&mut self) {
        self.start_node(CLASS_REF_TYPE);
        self.bump(); // class
        self.bump(); // of
        self.parse_type_ref(&[SEMICOLON]);
        self.finish_node();
    }

    /// `ClassType = "class" {ClassModifier} ["(" TypeRef {"," TypeRef} ")"] [ClassBody "end"]`
    /// (`docs/spec/objects.md` chapter 1). `class;` is a forward declaration.
    fn parse_class_type(&mut self) {
        self.start_node(CLASS_TYPE);
        let class_tok = self.current_tok();
        self.bump(); // class
        if self.at(SEMICOLON) {
            self.finish_node();
            return;
        }
        // Modifiers: `abstract` / `sealed`, unless the word is a field name (`abstract: Integer`)
        let mut seen: Vec<SyntaxKind> = Vec::new();
        loop {
            let kind = match self.current_lower().as_str() {
                "abstract" if self.at(IDENT) => ABSTRACT_KW,
                "sealed" if self.at(IDENT) => SEALED_KW,
                _ => break,
            };
            if matches!(self.nth(1), COLON | COMMA) {
                break;
            }
            if seen.contains(&kind) {
                let tok = self.current_tok();
                let msg = format!("unexpected `{}`", self.text_of(tok));
                self.error_at(Code::E(401), msg, tok.range);
                self.start_node(ERROR_NODE);
                self.bump_as(kind);
                self.finish_node();
                continue;
            }
            seen.push(kind);
            self.bump_as(kind);
        }
        if self.at(L_PAREN) {
            self.start_node(CLASS_PARENTS);
            self.bump(); // (
            loop {
                self.parse_type_ref(&[R_PAREN, COMMA, SEMICOLON]);
                if self.at(COMMA) {
                    self.bump();
                    continue;
                }
                break;
            }
            self.expect(R_PAREN, &[SEMICOLON, END_KW, IDENT], &[]);
            self.finish_node();
        }
        self.hint_directives();
        if self.at(SEMICOLON) {
            self.finish_node();
            return;
        }
        if !self.enter_type_body(class_tok) {
            self.finish_node();
            return;
        }
        self.open_blocks.push((CLASS_KW, class_tok.range));
        self.parse_class_body(CLASS_BODY);
        self.open_blocks.pop();
        self.class_depth -= 1;
        self.finish_node();
    }

    /// `InterfaceType = "interface" ["(" TypeRef ")"] [GuidSpec] [InterfaceBody "end"]`
    /// (`docs/spec/objects.md` 7.1). `interface;` is a forward declaration, `interface(IParent);`
    /// a declaration without members.
    fn parse_interface_type(&mut self) {
        self.start_node(INTERFACE_TYPE);
        let intf_tok = self.current_tok();
        self.bump(); // interface
        self.hint_directives();
        if self.at(SEMICOLON) {
            self.finish_node();
            return;
        }
        if self.at(L_PAREN) {
            self.bump(); // (
            self.parse_type_ref(&[R_PAREN, COMMA, SEMICOLON]);
            if self.at(COMMA) {
                // One parent only (as in Delphi)
                let tok = self.current_tok();
                self.error_at(Code::E(400), "expected `)`, found `,`", tok.range);
                self.start_node(ERROR_NODE);
                while !self.at(R_PAREN) && !self.at(SEMICOLON) && !self.at_eof() {
                    self.bump();
                }
                self.finish_node();
            }
            self.expect(R_PAREN, &[SEMICOLON, END_KW, IDENT], &[]);
            self.hint_directives();
            if self.at(SEMICOLON) {
                self.finish_node();
                return;
            }
        }
        // A GUID is a string literal in brackets; any other `[` starts the first member's
        // attributes (`docs/spec/objects.md` 7.1)
        if self.at(L_BRACK) && self.nth(1) == STRING_LIT {
            self.start_node(GUID_SPEC);
            self.bump(); // [
            self.parse_expr_or_missing(&[R_BRACK]);
            self.expect(
                R_BRACK,
                &[PROCEDURE_KW, FUNCTION_KW, PROPERTY_KW, END_KW],
                &[],
            );
            self.finish_node();
        }
        if !self.enter_type_body(intf_tok) {
            self.finish_node();
            return;
        }
        self.open_blocks.push((INTERFACE_KW, intf_tok.range));
        self.parse_class_body(INTERFACE_BODY);
        self.open_blocks.pop();
        self.class_depth -= 1;
        self.finish_node();
    }

    /// Before the body of a class or an interface: counts the nesting (`true`), or past the limit
    /// skips the body as a whole up to its `end` (E0413; `false`).
    fn enter_type_body(&mut self, tok: Token) -> bool {
        if self.class_depth < MAX_NESTING {
            self.class_depth += 1;
            return true;
        }
        // Nested types past the limit: the body is skipped as a whole
        self.error_at(
            Code::E(413),
            "type nesting is too deep (limit 256)",
            tok.range,
        )
        .notes
        .push("move the nested types out to the enclosing `type` section".into());
        self.start_node(ERROR_NODE);
        let mut depth = 0i32;
        let mut prev = self.current();
        while !self.at_eof() {
            let cur = self.current();
            match cur {
                // `class` opens a body only as a type (`class procedure` has no `end`)
                CLASS_KW | INTERFACE_KW if prev != EQ || recovery::class_has_no_end(self) => {}
                RECORD_KW | CLASS_KW | INTERFACE_KW | BEGIN_KW | CASE_KW | TRY_KW => depth += 1,
                END_KW if depth > 0 => depth -= 1,
                END_KW => break,
                _ => {}
            }
            prev = cur;
            self.bump();
        }
        self.finish_node();
        if self.at(END_KW) {
            self.bump();
        }
        false
    }

    /// `MethodResolution = ("procedure" | "function") IDENT [TypeArgs] "." IDENT "=" IDENT ";"`
    /// (`docs/spec/objects.md` 7.1). Without type arguments the interface and its method are a
    /// `QUALIFIED_NAME`; with them (`IFoo<Integer>.Run`) the interface is a `GENERIC_TYPE_REF`
    /// followed by `.` and the method's name.
    fn parse_method_resolution(&mut self) {
        self.start_node(METHOD_RESOLUTION);
        self.bump(); // procedure / function
        if self.nth(1) == LT {
            let cp = self.checkpoint();
            self.parse_qualified_name_in(None);
            self.start_node_at(cp, GENERIC_TYPE_REF);
            self.bump(); // <
            self.parse_type_ref(&[GT, COMMA]);
            while self.at(COMMA) {
                self.bump();
                self.parse_type_ref(&[GT, COMMA]);
            }
            self.expect_closing_gt(&[DOT, EQ, SEMICOLON]);
            self.finish_node();
            self.expect(DOT, &[IDENT, EQ, SEMICOLON, END_KW], &[]);
            if self.at(IDENT) {
                self.bump();
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
            }
            self.expect(EQ, &[IDENT, SEMICOLON, END_KW], &[]);
        } else {
            self.parse_qualified_name();
            self.bump(); // =
        }
        if self.at(IDENT) {
            self.bump();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        if !self.at(END_KW) {
            self.expect(SEMICOLON, &[IDENT, END_KW], &[]);
        }
        self.finish_node();
    }

    /// Whether the current `procedure` / `function` starts a method resolution clause: a
    /// qualified name of two parts followed by `=` (`procedure IFoo.Run = DoRun;`), or a name
    /// with type arguments whose matching `>` is followed by `.` (`procedure IFoo<T>.Run = DoRun;`;
    /// a generic method's heading `function Foo<T>(…)` has `(`, `:` or `;` there).
    fn at_method_resolution(&self) -> bool {
        if !matches!(self.current(), PROCEDURE_KW | FUNCTION_KW) || self.nth(1) != IDENT {
            return false;
        }
        match self.nth(2) {
            DOT => self.nth(3) == IDENT && self.nth(4) == EQ,
            LT => self
                .scan_type_args(self.index_of_nth(2))
                .is_some_and(|after| self.tokens[after].kind == DOT),
            _ => false,
        }
    }

    /// The hint directive at the `n`-th token, if it is one: `deprecated` / `experimental` /
    /// `platform` (context-sensitive) or `library` (reserved).
    fn hint_kind_at(&self, n: usize) -> Option<SyntaxKind> {
        match self.nth(n) {
            LIBRARY_KW => Some(LIBRARY_KW),
            IDENT => match self.nth_lower(n).as_str() {
                "deprecated" => Some(DEPRECATED_KW),
                "experimental" => Some(EXPERIMENTAL_KW),
                "platform" => Some(PLATFORM_KW),
                _ => None,
            },
            _ => None,
        }
    }

    /// Hint directives after `class` / `class(…)` / `interface` / `interface(…)` and at the end
    /// of a type, constant, variable, field or property declaration: `deprecated` /
    /// `experimental` / `platform` / `library` followed by `;`, a string literal or another hint
    /// directive (`docs/spec/attributes.md` 6.1). Each one is a `HINT_DIRECTIVE` node.
    fn hint_directives(&mut self) {
        if self.hint_kind_at(0).is_none()
            || !(matches!(self.nth(1), SEMICOLON | STRING_LIT) || self.hint_kind_at(1).is_some())
        {
            return;
        }
        let mut seen = Vec::new();
        while let Some(kind) = self.hint_kind_at(0) {
            self.hint_directive(HINT_DIRECTIVE, kind, &mut seen);
        }
    }

    /// One hint directive `kind` at the current token, as a `node` (`HINT_DIRECTIVE`,
    /// `ROUTINE_DIRECTIVE` or `METHOD_DIRECTIVE`) with its description (a single string literal
    /// after `deprecated` / `experimental`). The same directive written again in one declaration
    /// (`seen`) is E0401 and goes into an `ERROR` node (`docs/spec/attributes.md` 6.1).
    fn hint_directive(&mut self, node: SyntaxKind, kind: SyntaxKind, seen: &mut Vec<SyntaxKind>) {
        let duplicate = seen.contains(&kind);
        if duplicate {
            let tok = self.current_tok();
            let msg = format!("unexpected `{}`", self.text_of(tok));
            self.error_at(Code::E(401), msg, tok.range);
            self.start_node(ERROR_NODE);
        } else {
            seen.push(kind);
            self.start_node(node);
        }
        if kind == LIBRARY_KW {
            self.bump();
        } else {
            self.bump_as(kind);
        }
        if matches!(kind, DEPRECATED_KW | EXPERIMENTAL_KW) && self.at(STRING_LIT) {
            self.bump();
        }
        self.finish_node();
    }

    /// `ClassBody "end"`: members and visibility sections up to the class's `end`. An interface's
    /// body (`kind` = `INTERFACE_BODY`) is read the same way.
    fn parse_class_body(&mut self, kind: SyntaxKind) {
        self.start_node(kind);
        loop {
            match self.current() {
                END_KW => break,
                PROCEDURE_KW | FUNCTION_KW if self.at_method_resolution() => {
                    self.parse_method_resolution()
                }
                IDENT if self.at_visibility() => self.parse_visibility(),
                IDENT => self.parse_field_decl(),
                L_BRACK => self.parse_attributed_member(),
                VAR_KW => self.parse_class_var_section(false),
                CONST_KW => self.parse_const_section(),
                TYPE_KW => self.parse_type_section(),
                PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW => {
                    self.parse_method_decl()
                }
                PROPERTY_KW => self.parse_property_decl(),
                CLASS_KW => match self.nth(1) {
                    VAR_KW => self.parse_class_var_section(true),
                    PROPERTY_KW => self.parse_property_decl(),
                    PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW => {
                        self.parse_method_decl()
                    }
                    IDENT if self.nth_lower(1) == "operator" => self.parse_method_decl(),
                    _ => {
                        let tok = self.current_tok();
                        self.bump_error_node();
                        let next = self.current_tok();
                        if !self.pending_has_lex_error() {
                            let msg = format!(
                                "expected `procedure`, `function` or `var` after `class`, found {}",
                                self.found_text(next)
                            );
                            self.error_at(Code::E(400), msg, tok.range);
                        }
                    }
                },
                SEMICOLON => self.bump(),
                c if c == EOF || is_sync(c) || c == BEGIN_KW || c == IMPLEMENTATION_KW => {
                    // Unclosed class: supply `end`
                    self.supply_diag(
                        Code::E(400),
                        format!(
                            "expected `end`, found {}",
                            self.found_text(self.current_tok())
                        ),
                        Some("end"),
                    );
                    self.finish_node();
                    return;
                }
                _ => {
                    let tok = self.current_tok();
                    if !self.pending_has_lex_error() {
                        let msg = format!(
                            "expected a member declaration, found {}",
                            self.found_text(tok)
                        );
                        self.error_at(Code::E(405), msg, tok.range);
                    }
                    self.bump_error_node();
                }
            }
        }
        self.finish_node();
        self.bump(); // end
    }

    /// Puts the current token into an `ERROR` node.
    fn bump_error_node(&mut self) {
        self.start_node(ERROR_NODE);
        self.bump();
        self.finish_node();
    }

    /// Whether the current identifier starts a visibility section: a visibility word not followed
    /// by `:` or `,` (a field named `private` is a field; `docs/spec/objects.md` chapter 1).
    fn at_visibility(&self) -> bool {
        matches!(
            self.current_lower().as_str(),
            "private" | "protected" | "public" | "published" | "strict" | "automated"
        ) && !matches!(self.nth(1), COLON | COMMA)
    }

    /// `VisibilitySection = ["strict"] ("private" | "protected") | "public" | "published"`.
    /// `automated` (COM) is E3010.
    fn parse_visibility(&mut self) {
        self.start_node(VISIBILITY);
        let lower = self.current_lower();
        match lower.as_str() {
            "strict" => {
                self.bump_as(STRICT_KW);
                match self.current_lower().as_str() {
                    "private" if self.at(IDENT) => self.bump_as(PRIVATE_KW),
                    "protected" if self.at(IDENT) => self.bump_as(PROTECTED_KW),
                    _ => {
                        let msg = format!(
                            "expected `private`, found {}",
                            self.found_text(self.current_tok())
                        );
                        self.supply_diag(Code::E(400), msg, Some("private"));
                    }
                }
            }
            "automated" => {
                let tok = self.current_tok();
                self.error_at(
                    Code::E(3010),
                    "`automated` is not supported in Puy",
                    tok.range,
                )
                .notes
                .push("Puy does not support COM".into());
                self.bump_as(AUTOMATED_KW);
            }
            _ => {
                let kind = SyntaxKind::contextual_directive(&lower).unwrap_or(IDENT);
                self.bump_as(kind);
            }
        }
        self.finish_node();
    }

    // ---- Attributes (`docs/spec/attributes.md` 1.1, 1.3) ----

    /// The position (as for `nth`) of the first token after the attribute lists starting at
    /// `nth(start)`: `start` itself when none starts there. Brackets and parentheses are counted
    /// to find each list's `]`; an unclosed list ends at the first `;` or at the end of the file.
    fn attributes_end(&self, start: usize) -> usize {
        let mut i = start;
        while self.nth(i) == L_BRACK {
            let mut depth = 0u32;
            loop {
                match self.nth(i) {
                    L_BRACK | L_PAREN => depth += 1,
                    R_BRACK | R_PAREN => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    SEMICOLON | EOF => return i,
                    _ => {}
                }
                i += 1;
            }
        }
        i
    }

    /// `Attributes = AttrList {AttrList}` before a declaration: read, and the declaration that
    /// [`Parser::start_decl`] starts next gets them as its first children.
    fn parse_leading_attributes(&mut self) {
        if self.at(L_BRACK) {
            let cp = self.checkpoint();
            self.parse_attribute_lists();
            self.attr_start = Some(cp);
        }
    }

    /// Starts the node of a declaration, at the attributes read before it if any.
    fn start_decl(&mut self, kind: SyntaxKind) {
        match self.attr_start.take() {
            Some(cp) => self.start_node_at(cp, kind),
            None => self.start_node(kind),
        }
    }

    /// `AttrList {AttrList}` where the current token may be `[`.
    fn parse_attribute_lists(&mut self) {
        while self.at(L_BRACK) {
            self.parse_attribute_list();
        }
    }

    /// `AttrList = "[" Attribute {"," Attribute} "]"`, `Attribute = QualifiedName ["(" [AttrArg
    /// {"," AttrArg}] ")"]`.
    fn parse_attribute_list(&mut self) {
        self.start_node(ATTRIBUTE_LIST);
        self.bump(); // [
        loop {
            if self.at(IDENT) {
                self.start_node(ATTRIBUTE);
                self.parse_qualified_name();
                if self.at(L_PAREN) {
                    self.parse_arg_list(&[R_BRACK]);
                }
                self.finish_node();
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
            }
            if self.at(COMMA) {
                self.bump();
                continue;
            }
            break;
        }
        self.expect(R_BRACK, &[IDENT], &[]);
        self.finish_node();
    }

    /// A member of a class body starting with attributes: a field, a method (`class operator`
    /// included) or a property gets them; before anything else they are E3401.
    fn parse_attributed_member(&mut self) {
        let k = self.attributes_end(0);
        let member = match self.nth(k) {
            IDENT => {
                !matches!(
                    self.nth_lower(k).as_str(),
                    "private" | "protected" | "public" | "published" | "strict" | "automated"
                ) || matches!(self.nth(k + 1), COLON | COMMA)
            }
            PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW | PROPERTY_KW => true,
            CLASS_KW => {
                matches!(
                    self.nth(k + 1),
                    PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW | PROPERTY_KW
                ) || (self.nth(k + 1) == IDENT && self.nth_lower(k + 1) == "operator")
            }
            _ => false,
        };
        if !member {
            return self.attributes_not_allowed_here();
        }
        match self.nth(k) {
            IDENT => self.parse_field_decl(),
            PROPERTY_KW => {
                self.parse_leading_attributes();
                self.parse_property_decl();
            }
            CLASS_KW if self.nth(k + 1) == PROPERTY_KW => {
                self.parse_leading_attributes();
                self.parse_property_decl();
            }
            _ => {
                self.parse_leading_attributes();
                self.parse_method_decl();
            }
        }
    }

    /// Whether attributes before a routine declaration start here (`docs/spec/attributes.md`
    /// 1.3).
    fn at_attributed_routine(&self) -> bool {
        let k = self.attributes_end(0);
        matches!(
            self.nth(k),
            PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW
        ) || (self.nth(k) == CLASS_KW
            && matches!(
                self.nth(k + 1),
                PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW
            ))
    }

    /// Attributes where none can be written (`docs/spec/attributes.md` 1.2, 1.3): E3401 at the
    /// lists, which go into an `ERROR` node; what follows is read as usual.
    fn attributes_not_allowed_here(&mut self) {
        let start = self.current_tok().range.start();
        self.start_node(ERROR_NODE);
        self.parse_attribute_lists();
        self.finish_node();
        let range = TextRange::new(start, self.last_end.into());
        self.error_at(Code::E(3401), "attributes are not allowed here", range)
            .notes
            .push(ATTRIBUTE_PLACES_NOTE.into());
    }

    /// `["class"] "var" FieldDecl {FieldDecl}`: the section goes on while fields follow (up to a
    /// visibility section or the next member keyword).
    fn parse_class_var_section(&mut self, class: bool) {
        self.start_node(CLASS_VAR_SECTION);
        if class {
            self.bump(); // class
        }
        self.bump(); // var
        while (self.at(IDENT) && !self.at_visibility())
            || (self.at(L_BRACK) && self.nth(self.attributes_end(0)) == IDENT)
        {
            self.parse_field_decl();
        }
        self.finish_node();
    }

    /// `MethodHeading = ["class"] ("procedure" | "function" | "constructor" | "destructor") IDENT
    /// [FormalParams] [":" TypeRef] ";" {MethodDirective ";"}` (`class operator` is read the same way).
    fn parse_method_decl(&mut self) {
        self.start_decl(METHOD_DECL);
        self.start_node(ROUTINE_HEADER);
        if self.at(CLASS_KW) {
            self.bump();
        }
        let is_operator = self.at_ident("operator");
        let is_function = self.at(FUNCTION_KW) || is_operator;
        if is_operator {
            self.bump_as(OPERATOR_KW);
        } else {
            self.bump();
        }
        if is_operator && matches!(self.current(), IDENT | IN_KW) {
            self.parse_operator_name();
        } else if self.at(IDENT) {
            self.parse_generic_name(&[L_PAREN, COLON, SEMICOLON]);
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        if self.at(L_PAREN) {
            self.parse_param_list();
        }
        if is_function && self.at(COLON) {
            self.bump();
            self.start_node(RETURN_TYPE);
            self.parse_type_spec(&[SEMICOLON], TypeCtx::Return);
            self.finish_node();
        } else if is_function && matches!(self.current(), IDENT | STRING_KW) {
            self.expect(COLON, &[IDENT, STRING_KW], &[]);
            self.start_node(RETURN_TYPE);
            self.parse_type_spec(&[SEMICOLON], TypeCtx::Return);
            self.finish_node();
        }
        self.finish_node(); // ROUTINE_HEADER
        if !self.at(END_KW) {
            self.expect(SEMICOLON, &[IDENT, END_KW], &[]);
        }
        let mut seen_hints = Vec::new();
        while let Some(kind) = self.method_directive_kind() {
            if matches!(
                kind,
                DEPRECATED_KW | EXPERIMENTAL_KW | PLATFORM_KW | LIBRARY_KW
            ) {
                self.hint_directive(METHOD_DIRECTIVE, kind, &mut seen_hints);
                if !self.at(END_KW) {
                    self.expect(SEMICOLON, &[IDENT, END_KW], &[]);
                }
                continue;
            }
            self.start_node(METHOD_DIRECTIVE);
            let takes_arg = matches!(kind, EXTERNAL_KW | MESSAGE_KW) || self.at_ident("dispid");
            if kind == INLINE_KW || kind == LIBRARY_KW {
                self.bump();
            } else {
                self.bump_as(kind);
            }
            if takes_arg {
                // Directives taking an argument: everything up to the next `;`
                while !self.at(SEMICOLON) && !self.at(END_KW) && !self.at_eof() {
                    self.bump();
                }
            }
            self.finish_node();
            if !self.at(END_KW) {
                self.expect(SEMICOLON, &[IDENT, END_KW], &[]);
            }
        }
        self.finish_node();
    }

    /// The kind of the method directive at the current token, if it is one.
    fn method_directive_kind(&self) -> Option<SyntaxKind> {
        match self.current() {
            INLINE_KW => return Some(INLINE_KW),
            LIBRARY_KW => return Some(LIBRARY_KW),
            IDENT => {}
            _ => return None,
        }
        if matches!(self.nth(1), COLON | COMMA) {
            // A field after the method
            return None;
        }
        let lower = self.current_lower();
        Some(match lower.as_str() {
            "virtual" => VIRTUAL_KW,
            "dynamic" => DYNAMIC_KW,
            "abstract" => ABSTRACT_KW,
            "override" => OVERRIDE_KW,
            "reintroduce" => REINTRODUCE_KW,
            "final" => FINAL_KW,
            "static" => STATIC_KW,
            "message" => MESSAGE_KW,
            // `dispid` has no kind of its own (COM; E3010)
            "dispid" => IDENT,
            _ => return routine_directive_kind(&lower),
        })
    }

    /// `PropertyDecl = ["class"] "property" IDENT [TypeParams] [PropertyParams] [":" TypeRef]
    /// {PropertySpec} ";" ["default" ";"]` (`docs/spec/objects.md` chapter 1,
    /// `docs/spec/generics.md` 2.1).
    fn parse_property_decl(&mut self) {
        self.start_decl(PROPERTY_DECL);
        if self.at(CLASS_KW) {
            self.bump();
        }
        self.bump(); // property
        if self.at(IDENT) {
            self.bump();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        if self.at(LT) {
            // Read so that semantic analysis reports E0757 (`docs/spec/generics.md` 2.1)
            self.parse_type_params(&[L_BRACK, COLON, SEMICOLON]);
        }
        if self.at(L_BRACK) {
            self.start_node(PROPERTY_PARAMS);
            self.bump(); // [
            loop {
                self.parse_param_group();
                if self.at(SEMICOLON) {
                    self.bump();
                    continue;
                }
                break;
            }
            self.expect(R_BRACK, &[COLON, SEMICOLON], &[]);
            self.finish_node();
        }
        if self.at(COLON) {
            self.bump();
            self.start_node(RETURN_TYPE);
            self.parse_type_ref(&[SEMICOLON]);
            self.finish_node();
        }
        loop {
            let lower = self.current_lower();
            let kind = match lower.as_str() {
                _ if !self.at(IDENT) => break,
                "index" => INDEX_KW,
                "read" => READ_KW,
                "write" => WRITE_KW,
                "stored" => STORED_KW,
                "default" => DEFAULT_KW,
                "nodefault" => NODEFAULT_KW,
                "readonly" => READONLY_KW,
                "writeonly" => WRITEONLY_KW,
                "implements" => IMPLEMENTS_KW,
                "dispid" => IDENT,
                _ => break,
            };
            self.start_node(PROPERTY_SPEC);
            self.bump_as(kind);
            match kind {
                READ_KW | WRITE_KW => {
                    if self.at(IDENT) {
                        self.parse_qualified_name();
                    } else {
                        self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                    }
                }
                IMPLEMENTS_KW => loop {
                    self.parse_type_ref(&[SEMICOLON, COMMA]);
                    if self.at(COMMA) {
                        self.bump();
                        continue;
                    }
                    break;
                },
                INDEX_KW | STORED_KW | IDENT => {
                    self.parse_expr_or_missing(&[SEMICOLON]);
                }
                DEFAULT_KW if !self.at(SEMICOLON) && can_start_expr(self.current()) => {
                    self.parse_expr_or_missing(&[SEMICOLON]);
                }
                _ => {}
            }
            self.finish_node();
        }
        self.hint_directives();
        if !self.at(END_KW) {
            self.expect(SEMICOLON, &[IDENT, END_KW], &[]);
        }
        // `; default;`: a default array property (`docs/spec/objects.md` 12.1)
        if self.at_ident("default") && self.nth(1) == SEMICOLON {
            self.bump_as(DEFAULT_KW);
            self.bump();
        }
        self.finish_node();
    }

    /// A procedural or anonymous method type where only a type name can be written (E0404; the
    /// type is read into an error node).
    fn anonymous_proc_type_here(&mut self, stop: &[SyntaxKind]) {
        let tok = self.current_tok();
        self.error_at(Code::E(404), "expected a type name", tok.range)
            .notes
            .push("declare the type in a `type` section and use its name".into());
        self.start_node(ERROR_NODE);
        self.parse_proc_or_ref_type(stop);
        self.finish_node();
    }

    /// `ProcType` or `RefType` (`docs/spec/objects.md` 9.1), at `procedure`, `function` or
    /// `reference to`.
    fn parse_proc_or_ref_type(&mut self, stop: &[SyntaxKind]) {
        if self.at_ident("reference") {
            self.start_node(REF_TYPE);
            self.bump_as(REFERENCE_KW);
            self.bump(); // to
            if matches!(self.current(), PROCEDURE_KW | FUNCTION_KW) {
                // `reference to … of object` is E0400 at `of` (left to the caller)
                self.parse_proc_type(stop, false);
            } else {
                self.expect(PROCEDURE_KW, &[], &[]);
            }
            self.finish_node();
        } else {
            self.parse_proc_type(stop, true);
        }
    }

    /// `ProcType`: `procedure` / `function` with its parameters and return type, `of object`
    /// (when `of_object` allows it), and the calling conventions after `;` (W0009).
    fn parse_proc_type(&mut self, stop: &[SyntaxKind], of_object: bool) {
        self.start_node(PROC_TYPE);
        let is_function = self.at(FUNCTION_KW);
        self.bump();
        if self.at(L_PAREN) {
            self.parse_param_list();
        }
        if is_function
            && (self.expect(COLON, &[IDENT, STRING_KW], &[])
                || self.at(IDENT)
                || self.at(STRING_KW))
        {
            self.start_node(RETURN_TYPE);
            let mut until = stop.to_vec();
            until.push(OF_KW);
            self.parse_type_spec(&until, TypeCtx::Return);
            self.finish_node();
        }
        if of_object && self.at(OF_KW) && self.nth(1) == OBJECT_KW {
            self.bump();
            self.bump();
        }
        // `; cdecl` and the like: a calling convention followed by `;` or the end of the
        // declaration
        while self.at(SEMICOLON) && self.nth(1) == IDENT {
            let tok = self.tokens[self.index_of_nth(1)];
            let lower = self.text_of(tok).to_ascii_lowercase();
            let Some(kind) = routine_directive_kind(&lower).filter(|k| {
                matches!(
                    k,
                    CDECL_KW
                        | STDCALL_KW
                        | SAFECALL_KW
                        | REGISTER_KW
                        | PASCAL_KW
                        | WINAPI_KW
                        | EXPORT_KW
                        | NEAR_KW
                        | FAR_KW
                        | LOCAL_KW
                        | VARARGS_KW
                )
            }) else {
                break;
            };
            let after = self.nth(2);
            if !(after == SEMICOLON || after == EOF || stop.contains(&after)) {
                break;
            }
            self.bump(); // ;
            self.start_node(ROUTINE_DIRECTIVE);
            self.bump_as(kind);
            self.finish_node();
        }
        self.finish_node();
    }

    /// `TypeRef`. `stop` is the token ending this declaration (the skip target).
    fn parse_type_ref(&mut self, stop: &[SyntaxKind]) {
        let cur = self.current();
        match cur {
            IDENT if self.at_ident("reference") && self.nth(1) == TO_KW => {
                // Only a name can be written here (the argument of `TArray<…>`;
                // `docs/spec/objects.md` 9.1)
                self.anonymous_proc_type_here(stop);
            }
            IDENT => {
                // In a type position `<` after a name always starts type arguments: `TArray<T>`
                // (`docs/spec/types.md` chapter 1) and the generic types of M4 (reported by the
                // semantic analysis; `docs/spec/generics.md` 1.3)
                let tarray = self.current_lower() == "tarray" && self.nth(1) == LT;
                let cp = self.checkpoint();
                self.parse_qualified_name();
                if !self.at(LT) {
                    self.start_node_at(cp, TYPE_REF);
                    self.finish_node();
                    return;
                }
                self.start_node_at(cp, GENERIC_TYPE_REF);
                self.bump(); // <
                // A type that is not a name is reported and skipped to the `>` there
                if tarray {
                    self.parse_type_ref(&[GT]);
                } else {
                    self.parse_type_ref(&[GT, COMMA]);
                    while self.at(COMMA) {
                        self.bump();
                        self.parse_type_ref(&[GT, COMMA]);
                    }
                }
                self.expect_closing_gt(stop);
                self.finish_node();
                // A type nested in the instantiation (`TList<Integer>.TEnumerator`,
                // `TOuter<A>.TInner<B>`; `docs/spec/grammar.md` 1.3)
                while self.at(DOT) {
                    self.start_node_at(cp, NESTED_TYPE_REF);
                    self.bump(); // .
                    if self.at(IDENT) {
                        self.parse_qualified_name();
                    } else {
                        self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                        self.finish_node();
                        break;
                    }
                    if self.at(LT) {
                        self.bump();
                        self.parse_type_ref(&[GT, COMMA]);
                        while self.at(COMMA) {
                            self.bump();
                            self.parse_type_ref(&[GT, COMMA]);
                        }
                        self.expect_closing_gt(stop);
                    }
                    self.finish_node();
                }
            }
            STRING_KW => {
                self.start_node(TYPE_REF);
                self.bump();
                self.finish_node();
                if self.at(L_BRACK) {
                    let tok = self.current_tok();
                    self.error_at(
                        Code::E(3003),
                        "`string[N]` is not supported in Puy",
                        tok.range,
                    )
                    .notes
                    .push(
                        "use `string`; for bytes use `TBytes`, and for UTF-8 data use `UTF8String`"
                            .into(),
                    );
                    self.start_node(ERROR_NODE);
                    while !self.at(R_BRACK) && !self.at_eof() && !is_sync(self.current()) {
                        self.bump();
                    }
                    if self.at(R_BRACK) {
                        self.bump();
                    }
                    self.finish_node();
                }
            }
            CLASS_KW | INTERFACE_KW => {
                // A class, interface or helper type has to be declared in a `type` section
                // (`docs/spec/grammar.md` 1.3)
                let tok = self.current_tok();
                self.error_at(Code::E(404), "expected a type", tok.range)
                    .notes
                    .push("declare the type in a `type` section and use its name".into());
                self.skip_anonymous_class(stop);
            }
            DISPINTERFACE_KW | OBJECT_KW => {
                let tok = self.current_tok();
                if cur == OBJECT_KW {
                    self.error_at(Code::E(3002), "`object` is not supported in Puy", tok.range)
                        .notes
                        .push("use a `record` or a `class` instead".into());
                } else {
                    self.error_at(
                        Code::E(3010),
                        "`dispinterface` is not supported in Puy",
                        tok.range,
                    )
                    .notes
                    .push("Puy does not support COM".into());
                }
                recovery::skip_type_body(self);
            }
            PROCEDURE_KW | FUNCTION_KW => self.anonymous_proc_type_here(stop),
            ARRAY_KW | SET_KW | RECORD_KW | PACKED_KW | INT_LIT | STRING_LIT | MINUS | L_PAREN
            | CARET | FILE_KW => {
                let tok = self.current_tok();
                match cur {
                    CARET => {
                        self.error_at(Code::E(3004), "`^` is not supported in Puy", tok.range)
                            .notes
                            .push(
                                "use a class, a dynamic array or a `var` parameter instead".into(),
                            );
                    }
                    FILE_KW => {
                        self.error_at(Code::E(3006), "`file` is not supported in Puy", tok.range)
                            .notes
                            .push("use streams or `TFile` instead".into());
                    }
                    _ => {
                        // An enumeration, subrange, set, array or record type where only a name
                        // can be written (a `for var` loop variable, the argument of `TArray<…>`;
                        // `docs/spec/grammar.md` 1.3)
                        self.error_at(Code::E(404), "expected a type name", tok.range)
                            .notes
                            .push("declare the type in a `type` section and use its name".into());
                    }
                }
                self.start_node(ERROR_NODE);
                let mut depth = 0i32;
                while !self.at_eof() {
                    let c = self.current();
                    if depth == 0 && (stop.contains(&c) || c == SEMICOLON) {
                        break;
                    }
                    if depth == 0
                        && matches!(
                            c,
                            BEGIN_KW | CONST_KW | VAR_KW | PROCEDURE_KW | FUNCTION_KW | TYPE_KW
                        )
                    {
                        break;
                    }
                    match c {
                        RECORD_KW | CLASS_KW | OBJECT_KW | INTERFACE_KW | BEGIN_KW => depth += 1,
                        END_KW => {
                            depth -= 1;
                            if depth < 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    self.bump();
                }
                self.finish_node();
            }
            _ => {
                self.supply_diag(Code::E(404), "expected a type".into(), None);
            }
        }
    }

    fn skip_unsupported_section(&mut self) {
        let tok = self.current_tok();
        let kind = tok.kind;
        match kind {
            LABEL_KW => {
                self.error_at(Code::E(3001), "`label` is not supported in Puy", tok.range)
                    .notes
                    .push("use `Break`, `Continue`, `Exit` or an exception instead".into());
            }
            THREADVAR_KW => {
                self.error_at(
                    Code::E(3012),
                    "`threadvar` is not supported in Puy",
                    tok.range,
                )
                .notes
                .push("use a global variable; each isolate has its own copy".into());
            }
            _ => {
                self.error_at(
                    Code::E(3011),
                    "`exports` is not supported in Puy",
                    tok.range,
                )
                .notes
                .push(
                    "Puy has no DLLs; extend it with the Rust extension mechanism instead".into(),
                );
            }
        }
        recovery::skip_section(self);
    }

    // ---- Routines ----

    fn parse_routine_decl(&mut self, in_script: bool) {
        self.parse_routine_decl_in(in_script, false);
    }

    /// `class` followed by `procedure` / `function` / `constructor` / `destructor` / `operator`:
    /// the heading of a class method's body (`docs/spec/objects.md` chapter 1, 11.1).
    fn at_class_routine(&self) -> bool {
        self.at(CLASS_KW)
            && (matches!(
                self.nth(1),
                PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW
            ) || (self.nth(1) == IDENT && self.nth_lower(1) == "operator"))
    }

    /// Whether the current token starts a routine declaration in a routine body: a nested
    /// routine (`docs/spec/semantics.md` 4.9) or the body of a method of a local type, which may
    /// be a constructor, a destructor or a class method (`docs/spec/types.md` 1.1).
    fn at_routine_decl_in_body(&self) -> bool {
        matches!(
            self.current(),
            PROCEDURE_KW | FUNCTION_KW | CONSTRUCTOR_KW | DESTRUCTOR_KW
        ) || self.at_class_routine()
    }

    /// A routine heading in the `interface` section (`ROUTINE_HEADER_DECL`; `docs/spec/units.md`
    /// chapter 1). A body written after it is E0415 and goes into an `ERROR` node.
    fn parse_routine_heading_decl(&mut self) {
        self.parse_routine_decl_in(false, true);
    }

    fn parse_routine_decl_in(&mut self, in_script: bool, interface: bool) {
        self.start_decl(if interface {
            ROUTINE_HEADER_DECL
        } else {
            ROUTINE_DECL
        });
        let decl_start = self.current_tok().range.start();
        // Heading
        self.start_node(ROUTINE_HEADER);
        let mut is_function = false;
        let mut is_operator = false;
        if self.at(CLASS_KW) {
            self.bump();
            // `class operator TVec.Add(…): TVec;` (`docs/spec/objects.md` 11.1)
            if self.at_ident("operator") {
                is_function = true;
                is_operator = true;
                self.bump_as(OPERATOR_KW);
            }
        }
        if !is_function {
            is_function = self.at(FUNCTION_KW);
            self.bump();
        }
        let mut name = String::new();
        let mut name_range = TextRange::empty(self.last_end.into());
        // `procedure TFoo.Bar;`: the body of a method (`docs/spec/objects.md` chapter 1)
        let method = self.at(IDENT) && self.heading_name_is_qualified();
        if self.at(IDENT) {
            let tok = self.current_tok();
            name = self.text_of(tok).to_ascii_lowercase();
            name_range = tok.range;
            if is_operator {
                self.parse_operator_name();
            } else {
                self.parse_generic_name(&[L_PAREN, COLON, SEMICOLON]);
            }
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        if self.at(L_PAREN) {
            self.parse_param_list();
        }
        if is_function
            && (self.expect(COLON, &[IDENT, STRING_KW], &[])
                || self.at(IDENT)
                || self.at(STRING_KW))
        {
            self.start_node(RETURN_TYPE);
            self.parse_type_spec(&[SEMICOLON], TypeCtx::Return);
            self.finish_node();
        }
        self.finish_node(); // ROUTINE_HEADER
        self.expect(
            SEMICOLON,
            &[BEGIN_KW, CONST_KW, VAR_KW, IDENT, INLINE_KW, LIBRARY_KW],
            &[],
        );
        // Directives
        let mut has_forward = false;
        let mut seen_hints = Vec::new();
        loop {
            if method
                && self.at(IDENT)
                && matches!(
                    self.current_lower().as_str(),
                    "virtual"
                        | "dynamic"
                        | "abstract"
                        | "override"
                        | "reintroduce"
                        | "final"
                        | "static"
                )
            {
                // A method directive belongs to the declaration in the class (E0401)
                let tok = self.current_tok();
                let msg = format!("unexpected `{}`", self.text_of(tok));
                self.error_at(Code::E(401), msg, tok.range);
                self.start_node(ERROR_NODE);
                self.bump();
                self.finish_node();
                self.expect(SEMICOLON, &[BEGIN_KW, CONST_KW, VAR_KW, IDENT], &[]);
                continue;
            }
            let kind = if self.at(INLINE_KW) {
                Some(INLINE_KW)
            } else if self.at(LIBRARY_KW) {
                Some(LIBRARY_KW)
            } else if self.at(IDENT) {
                routine_directive_kind(&self.current_lower())
            } else {
                None
            };
            let Some(kind) = kind else { break };
            if matches!(
                kind,
                DEPRECATED_KW | EXPERIMENTAL_KW | PLATFORM_KW | LIBRARY_KW
            ) {
                self.hint_directive(ROUTINE_DIRECTIVE, kind, &mut seen_hints);
                self.expect(SEMICOLON, &[BEGIN_KW, CONST_KW, VAR_KW, IDENT], &[]);
                continue;
            }
            self.start_node(ROUTINE_DIRECTIVE);
            if kind == INLINE_KW || kind == LIBRARY_KW {
                self.bump();
            } else {
                self.bump_as(kind);
            }
            if kind == FORWARD_KW || kind == EXTERNAL_KW || kind == NATIVE_KW {
                // `external` has no body either (sema reports E3011; `grammar.md` 1.3), nor has
                // `native` (its body is in Rust)
                has_forward = true;
            }
            if kind == EXTERNAL_KW {
                // Directives that take arguments: everything up to the next `;` is part of the directive
                while !self.at(SEMICOLON)
                    && !self.at_eof()
                    && !self.at(BEGIN_KW)
                    && !is_decl_start(self.current())
                {
                    self.bump();
                }
            }
            self.finish_node();
            self.expect(SEMICOLON, &[BEGIN_KW, CONST_KW, VAR_KW, IDENT], &[]);
        }
        let semi_end = self.last_end;
        if interface {
            // Only `begin` can be told apart from the next section here (`var` / `const` start the
            // next section of the `interface` part)
            if self.at(BEGIN_KW) {
                let tok = self.current_tok();
                self.error_at(
                    Code::E(415),
                    "a routine body is not allowed in the interface section",
                    tok.range,
                )
                .notes
                .push("write the body in the `implementation` section".into());
                self.start_node(ERROR_NODE);
                self.parse_compound_stmt();
                self.finish_node();
                self.expect_semicolon_after_body();
            }
            self.finish_node(); // ROUTINE_HEADER_DECL
            return;
        }
        // Body
        if has_forward {
            // Do not read a body
        } else if matches!(
            self.current(),
            CONST_KW | VAR_KW | TYPE_KW | LABEL_KW | RESOURCESTRING_KW | BEGIN_KW
        ) || self.at_routine_decl_in_body()
        {
            // A body starting with a routine declaration (a nested routine or the body of a
            // method of a local type) or with a local `type` / `label` / `resourcestring` section
            // (E3001 / E0416) (1.3)
            if self.parse_routine_body(false, in_script) {
                self.expect_semicolon_after_body();
            }
        } else if self.in_program_decls
            && !in_script
            && is_stmt_start(self.current())
            && !is_decl_start(self.current())
        {
            self.supply("begin");
            self.parse_routine_body(true, false);
            self.expect_semicolon_after_body();
        } else if is_decl_start(self.current())
            || self.at(DOT)
            || self.at_eof()
            || self.at(BEGIN_KW)
            || self.at(USES_KW)
            || (in_script && is_stmt_start(self.current()))
        {
            // No body
            if !name.is_empty() {
                self.bodyless.push(BodylessDecl {
                    range: TextRange::new(decl_start, semi_end.into()),
                    name,
                    name_range,
                    insert_at: semi_end.into(),
                    in_script,
                });
            }
        } else {
            // A token not allowed as a continuation after a syntactically complete construct
            let tok = self.current_tok();
            if !self.pending_has_lex_error() {
                let msg = format!("unexpected {}", self.found_text(tok));
                self.error_at(Code::E(401), msg, tok.range);
            }
            // Skip up to and including `;`, then read the body if one follows
            self.skip_until(Some(SEMICOLON), &[]);
            if matches!(self.current(), CONST_KW | VAR_KW | BEGIN_KW) {
                if self.parse_routine_body(false, in_script) {
                    self.expect_semicolon_after_body();
                }
            } else if !name.is_empty() {
                self.bodyless.push(BodylessDecl {
                    range: TextRange::new(decl_start, semi_end.into()),
                    name,
                    name_range,
                    insert_at: semi_end.into(),
                    in_script,
                });
            }
        }
        self.finish_node(); // ROUTINE_DECL
    }

    /// The `;` after a routine body. Closing with `end.` by mistake (next is `.`) is left to E0407.
    fn expect_semicolon_after_body(&mut self) {
        if self.at(DOT) && self.nth(1) != EOF {
            return;
        }
        self.expect(
            SEMICOLON,
            &[IDENT, BEGIN_KW, PROCEDURE_KW, FUNCTION_KW, CONST_KW, VAR_KW],
            &[],
        );
    }

    fn parse_param_list(&mut self) {
        self.start_node(PARAM_LIST);
        self.bump(); // (
        if !self.at(R_PAREN) {
            loop {
                self.parse_param_group();
                if self.at(SEMICOLON) {
                    self.bump();
                    continue;
                }
                break;
            }
        }
        self.expect(R_PAREN, &[COLON, SEMICOLON], &[]);
        self.finish_node();
    }

    fn parse_param_group(&mut self) {
        self.parse_leading_attributes();
        self.start_decl(PARAM_GROUP);
        let mut modifier: Option<SyntaxKind> = None;
        if self.at(CONST_KW) || self.at(VAR_KW) {
            modifier = Some(self.current());
            self.bump();
        } else if self.at_ident("out") {
            modifier = Some(OUT_KW);
            self.bump_as(OUT_KW);
        }
        if modifier.is_some() {
            // `const [Ref] S: string` (`docs/spec/attributes.md` 1.3)
            self.parse_attribute_lists();
        }
        if self.at(IDENT) {
            self.start_node(IDENT_LIST);
            self.bump();
            while self.at(COMMA) {
                self.bump();
                if self.at(IDENT) {
                    self.bump();
                } else {
                    self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                    break;
                }
            }
            self.finish_node();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
            self.skip_until(None, &[R_PAREN, COLON]);
        }
        if self.at(COLON) {
            self.bump();
            self.parse_type_spec(&[R_PAREN, SEMICOLON, EQ], TypeCtx::Param);
            if self.at(EQ) {
                // A default value (`docs/spec/semantics.md` 4.8)
                self.start_node(DEFAULT_VALUE);
                self.bump();
                self.parse_expr_or_missing(&[R_PAREN, SEMICOLON]);
                self.finish_node();
            }
        } else if matches!(self.current(), SEMICOLON | R_PAREN) {
            if modifier.is_some() {
                let range = TextRange::new(
                    self.current_tok().range.start(),
                    self.current_tok().range.start(),
                );
                let _ = range;
                let d = Diagnostic::error(
                    Code::E(3005),
                    "untyped parameters are not supported in Puy",
                    Stage::Parser,
                )
                .with_primary(self.span(TextRange::empty(self.last_end.into())), "")
                .with_note("give the parameter a type such as `TBytes`");
                self.push_diag(d);
            } else {
                self.supply(":");
            }
        } else {
            self.expect(COLON, &[IDENT, STRING_KW], &[R_PAREN]);
            if self.at(IDENT) || self.at(STRING_KW) {
                self.parse_type_spec(&[R_PAREN, SEMICOLON, EQ], TypeCtx::Param);
            }
        }
        self.finish_node();
    }

    /// `RoutineBody`. `without_begin` is set when `begin` was supplied; `in_script` for a routine at the top level
    /// of a script. Returns whether a `CompoundStmt` was read (if not, no trailing `;` is required).
    fn parse_routine_body(&mut self, without_begin: bool, in_script: bool) -> bool {
        self.start_node(ROUTINE_BODY);
        let saved = self.in_program_decls;
        self.in_program_decls = false;
        self.routine_depth += 1;
        loop {
            match self.current() {
                CONST_KW => self.parse_const_section(),
                VAR_KW => self.parse_var_section(),
                _ if self.at_routine_decl_in_body() => {
                    if self.routine_depth >= MAX_NESTING {
                        self.skip_too_deep_routines();
                        break;
                    }
                    self.parse_routine_decl(false);
                }
                // A nested routine takes no attributes; they are read into it and refused by the
                // analysis (`docs/spec/attributes.md` 1.3)
                L_BRACK if self.at_attributed_routine() && self.routine_depth < MAX_NESTING => {
                    self.parse_leading_attributes();
                    self.parse_routine_decl(false);
                }
                L_BRACK => self.attributes_not_allowed_here(),
                TYPE_KW => self.parse_type_section(),
                RESOURCESTRING_KW => self.parse_resourcestring_section(),
                LABEL_KW | THREADVAR_KW | EXPORTS_KW => self.skip_unsupported_section(),
                _ => break,
            }
        }
        let mut has_compound = true;
        if without_begin && !self.at(BEGIN_KW) {
            self.parse_compound_stmt_without_begin();
        } else if self.at(BEGIN_KW) {
            self.parse_compound_stmt();
        } else if in_script {
            // At the top level of a script, `begin` is not guessed (1.3). Following statements are top-level statements.
            // No fix is attached (inserting `begin` would swallow the later top-level statements as the body)
            let tok = self.current_tok();
            let msg = format!("expected `begin`, found {}", self.found_text(tok));
            let before = self.diags.len();
            self.supply_diag(Code::E(400), msg, None);
            if self.diags.len() > before {
                let d = self
                    .diags
                    .last_mut()
                    .expect("the diagnostic was just pushed");
                d.notes.push(
                    "a body starts with `begin`; in a script, statements after the declarations are top-level statements".into(),
                );
            }
            has_compound = false;
        } else {
            self.supply("begin");
            if is_stmt_start(self.current()) {
                self.parse_compound_stmt_without_begin();
            }
        }
        self.routine_depth -= 1;
        self.in_program_decls = saved;
        self.finish_node();
        has_compound
    }

    /// When nested routines exceed the limit (E0413): make everything up to the end of the file an `ERROR` node
    /// (the range of a nested body cannot be determined from a chain of headings; `grammar.md` chapter 3).
    fn skip_too_deep_routines(&mut self) {
        let tok = self.current_tok();
        if !self.nesting_reported {
            self.nesting_reported = true;
            self.error_at(Code::E(413), "nesting is too deep (limit 256)", tok.range)
                .notes
                .push("move the nested routines to the top level".into());
        }
        self.routines_too_deep = true;
        self.start_node(ERROR_NODE);
        while !self.at_eof() {
            self.bump();
        }
        self.finish_node();
    }

    // ---- Statements ----

    fn parse_compound_stmt(&mut self) {
        self.start_node(COMPOUND_STMT);
        let begin = self.current_tok();
        self.bump(); // begin
        self.open_blocks.push((BEGIN_KW, begin.range));
        self.parse_stmt_list(END_KW);
        self.open_blocks.pop();
        if self.at(END_KW) {
            self.bump();
        }
        self.finish_node();
    }

    /// Body when `begin` was supplied (up to `end`).
    fn parse_compound_stmt_without_begin(&mut self) {
        self.start_node(COMPOUND_STMT);
        let at = TextRange::empty(self.last_end.into());
        self.open_blocks.push((BEGIN_KW, at));
        self.parse_stmt_list(END_KW);
        self.open_blocks.pop();
        if self.at(END_KW) {
            self.bump();
        }
        self.finish_node();
    }

    /// `StmtList`. `closer` is `end` or `until`.
    fn parse_stmt_list(&mut self, closer: SyntaxKind) {
        self.parse_stmt_list_in(closer, &[]);
    }

    /// `StmtList` that also ends before any of `stops` (the body of `try` ends at `except` / `finally`,
    /// an `except` block at `finally`).
    fn parse_stmt_list_in(&mut self, closer: SyntaxKind, stops: &[SyntaxKind]) {
        loop {
            if self.closing_all {
                return;
            }
            let cur = self.current();
            if cur == closer || stops.contains(&cur) {
                return;
            }
            match cur {
                EOF | DOT => {
                    self.unclosed_block(closer);
                    return;
                }
                END_KW if closer == UNTIL_KW => {
                    self.repeat_closed_by_end();
                    return;
                }
                END_KW | UNTIL_KW => {
                    // Mismatched closer: `until` where `end` is expected, etc.
                    let tok = self.current_tok();
                    if !self.pending_has_lex_error() {
                        let msg = format!(
                            "expected `{}`, found {}",
                            closer.token_text().unwrap(),
                            self.found_text(tok)
                        );
                        self.error_at(Code::E(400), msg, tok.range);
                    }
                    self.start_node(ERROR_NODE);
                    self.bump();
                    self.finish_node();
                    continue;
                }
                SEMICOLON => {
                    self.bump();
                    continue;
                }
                _ => {}
            }
            let before = self.pos;
            if !self.parse_statement_or_recover(true) {
                // Only put a token that cannot start a statement into an `ERROR` node (progress guarantee).
                // Resume reading statements from the next token (no `;` needed)
                continue;
            }
            if self.closing_all {
                return;
            }
            // After the statement
            if self.at(SEMICOLON) {
                self.bump();
            } else if self.at(closer)
                || self.at_eof()
                || matches!(self.current(), DOT | END_KW | UNTIL_KW)
                || stops.contains(&self.current())
            {
            } else if is_stmt_start(self.current()) {
                self.supply(";");
            } else if self.pos == before {
                self.unexpected_token_progress();
            } else {
                let tok = self.current_tok();
                if !self.pending_has_lex_error() {
                    let msg = format!("expected `;`, found {}", self.found_text(tok));
                    self.error_at(Code::E(400), msg, tok.range);
                }
                let mut sync = vec![closer];
                sync.extend_from_slice(stops);
                let consumed = self.skip_until(Some(SEMICOLON), &sync);
                if !consumed && self.pos == before {
                    self.unexpected_token_progress();
                }
            }
        }
    }

    /// `end` inside `repeat` (chapter 3). Reports one E0400 as if `until` were supplied.
    /// If the `end` is surplus (`end_is_surplus`), it is put into an `ERROR` node as a mistyped `until`;
    /// otherwise it is left to close an outer `begin`.
    fn repeat_closed_by_end(&mut self) {
        let tok = self.current_tok();
        if !self.pending_has_lex_error() {
            let (_, start) = *self
                .open_blocks
                .last()
                .expect("a StmtList closed by `until` was opened by `repeat`");
            let msg = format!("expected `until`, found {}", self.found_text(tok));
            let d = Diagnostic::error(Code::E(400), msg, Stage::Parser)
                .with_primary(self.span(tok.range), "")
                .with_secondary(self.span(start), "block starts here")
                .with_note("write `until` followed by the loop condition");
            self.push_diag(d);
        }
        let outer = &self.open_blocks[..self.open_blocks.len() - 1];
        let open_begins = outer
            .iter()
            .filter(|(k, _)| matches!(*k, BEGIN_KW | CASE_KW))
            .count();
        if self.end_is_surplus(open_begins) {
            self.start_node(ERROR_NODE);
            self.bump();
            self.finish_node();
        }
    }

    /// Whether the current `end` (found inside `repeat`) is surplus. Given `open_begins` outer `begin`s still open,
    /// it is surplus if `open_begins` `end`s that close them (unbalanced `end`s) already appear after
    /// this `end` ("`end` inside `repeat`" in chapter 3).
    /// If there is no outer `begin` (top level of a script, etc.), it is always surplus.
    ///
    /// Lookahead goes only to the end of this part: `.`, `EOF`, `until` at depth 0 (belonging to an outer `repeat`),
    /// the start of a section (`type`, `label`, `uses`, etc.), or `procedure` / `function` right after `;`.
    fn end_is_surplus(&self, open_begins: usize) -> bool {
        let mut closers = 0usize;
        // Open constructs. A `case` inside a `record` (variant part) shares the `record`'s `end`, so it is not pushed
        let mut open: Vec<SyntaxKind> = Vec::new();
        let mut prev = END_KW;
        let start = self.index_of_nth(0) + 1;
        for tok in &self.tokens[start..] {
            if closers == open_begins {
                return true;
            }
            let k = tok.kind;
            if k.is_skipped_by_parser() {
                continue;
            }
            match k {
                DOT | EOF => return false,
                TYPE_KW | LABEL_KW | USES_KW | RESOURCESTRING_KW | THREADVAR_KW | EXPORTS_KW
                | IMPLEMENTATION_KW | INITIALIZATION_KW | FINALIZATION_KW
                    if open.is_empty() =>
                {
                    return false;
                }
                PROCEDURE_KW | FUNCTION_KW if open.is_empty() && prev == SEMICOLON => {
                    return false;
                }
                CASE_KW if open.last() == Some(&RECORD_KW) => {}
                BEGIN_KW | CASE_KW | TRY_KW | ASM_KW | RECORD_KW | REPEAT_KW => open.push(k),
                UNTIL_KW => {
                    // `until` at depth 0 belongs to an outer `repeat`. Stop reading here
                    if open.pop().is_none() {
                        return false;
                    }
                }
                END_KW if open.is_empty() => closers += 1,
                END_KW => {
                    open.pop();
                }
                _ => {}
            }
            prev = k;
        }
        closers == open_begins
    }

    /// Blocks not closed at `.` or `EOF` (chapter 3).
    fn unclosed_block(&mut self, closer: SyntaxKind) {
        if self.closing_all {
            return;
        }
        self.closing_all = true;
        let found = self.current_tok();
        let Some(&(kind, start)) = self.open_blocks.last() else {
            return;
        };
        let expected = closer.token_text().unwrap();
        let msg = format!("expected `{}`, found {}", expected, self.found_text(found));
        let mut d = Diagnostic::error(Code::E(400), msg, Stage::Parser)
            .with_primary(self.span(TextRange::empty(self.last_end.into())), "");
        if found.kind != EOF {
            d = d.with_secondary(self.span(found.range), "found here");
        }
        d = d.with_secondary(self.span(start), "block starts here");
        if kind == TRY_KW {
            // The missing part of a `try` is not a single token; report it without a fix
        } else if self
            .open_blocks
            .iter()
            .all(|(k, _)| matches!(*k, BEGIN_KW | CASE_KW))
        {
            let n = self.open_blocks.len();
            let text = " end".repeat(n);
            d = d.with_fix(Fix::safe(
                format!("insert `{}`", text.trim_start()),
                vec![TextEdit::insert(self.file, self.last_end.into(), text)],
            ));
        } else {
            d = d.with_note("write `until` followed by the loop condition");
        }
        self.push_diag(d);
    }

    /// Reads a statement. If the token cannot start a statement, reports a diagnostic, advances one token, and returns false.
    fn parse_statement_or_recover(&mut self, at_list_level: bool) -> bool {
        // Labeled statement (`Done:`, `1:`): report the label as E3001, drop it, and read the following statement normally
        if matches!(self.current(), IDENT | INT_LIT) && self.nth(1) == COLON {
            let tok = self.current_tok();
            let name = self.text_of(tok).to_string();
            self.error_at(
                Code::E(3001),
                format!("label `{name}` is not supported in Puy"),
                tok.range,
            )
            .notes
            .push("use `Break`, `Continue`, `Exit` or an exception instead".into());
            self.start_node(ERROR_NODE);
            self.bump();
            self.bump();
            self.finish_node();
        }
        let cur = self.current();
        match cur {
            IDENT | STRING_KW | INT_LIT | FLOAT_LIT | STRING_LIT | NIL_KW | L_PAREN
            | INHERITED_KW | NOT_KW | MINUS | PLUS | AT | L_BRACK => self.parse_simple_stmt(),
            BEGIN_KW => {
                // The body of `begin` also counts toward the nesting depth (`grammar.md` chapter 3)
                if self.enter() {
                    self.parse_compound_stmt();
                    self.leave();
                } else {
                    recovery::skip_nested_statement(self);
                }
            }
            IF_KW => self.parse_if_stmt(at_list_level),
            WHILE_KW => self.parse_while_stmt(),
            REPEAT_KW => self.parse_repeat_stmt(),
            FOR_KW => self.parse_for_stmt(),
            VAR_KW => self.parse_inline_var_decl(),
            CONST_KW => self.parse_inline_const_decl(),
            RAISE_KW => self.parse_raise_stmt(),
            TRY_KW => self.parse_try_stmt(),
            CASE_KW => self.parse_case_stmt(),
            WITH_KW | GOTO_KW | ASM_KW => {
                let tok = self.current_tok();
                match cur {
                    WITH_KW => {
                        self.error_at(Code::E(3000), "`with` is not supported in Puy", tok.range)
                            .notes
                            .push("use an inline variable (`var R := …;`) and qualify the fields with it".into());
                    }
                    GOTO_KW => {
                        self.error_at(Code::E(3001), "`goto` is not supported in Puy", tok.range)
                            .notes
                            .push("use `Break`, `Continue`, `Exit` or an exception instead".into());
                    }
                    ASM_KW => {
                        self.error_at(Code::E(3008), "`asm` is not supported in Puy", tok.range)
                            .notes
                            .push(
                                "Puy runs on a virtual machine and cannot execute assembly".into(),
                            );
                    }
                    _ => unreachable!("the outer arm matches only `with`, `goto` and `asm`"),
                }
                recovery::skip_statement(self);
            }
            _ => {
                if self.pending_has_lex_error() {
                    // Read as an expression fill-in
                    self.parse_simple_stmt();
                } else {
                    self.unexpected_token_progress();
                    return false;
                }
            }
        }
        true
    }

    /// `RaiseStmt = "raise" [ Expr [ "at" Expr ] ]`. The `at` part is E3004 (`docs/spec/exceptions.md` 4).
    fn parse_raise_stmt(&mut self) {
        self.start_node(RAISE_STMT);
        self.bump(); // raise
        if matches!(
            self.current(),
            IDENT
                | STRING_KW
                | INT_LIT
                | FLOAT_LIT
                | STRING_LIT
                | NIL_KW
                | L_PAREN
                | INHERITED_KW
                | NOT_KW
                | MINUS
                | PLUS
                | AT
                | L_BRACK
        ) || self.pending_has_lex_error()
        {
            self.parse_expr_or_missing(&[]);
            if self.at_ident("at") {
                let tok = self.current_tok();
                self.error_at(Code::E(3004), "`at` is not supported in Puy", tok.range)
                    .notes
                    .push("use a class, a dynamic array or a `var` parameter instead".into());
                self.start_node(ERROR_NODE);
                // To the end of the statement
                while !matches!(
                    self.current(),
                    SEMICOLON | END_KW | ELSE_KW | UNTIL_KW | EOF
                ) {
                    self.bump();
                }
                self.finish_node();
            }
        }
        self.finish_node();
    }

    /// `TryStmt` (`docs/spec/exceptions.md` 4). The bodies of `try`, `except`, `finally`, the handler
    /// `else` and each `on` count toward the nesting depth.
    fn parse_try_stmt(&mut self) {
        self.start_node(TRY_STMT);
        let tok = self.current_tok();
        self.bump(); // try
        self.open_blocks.push((TRY_KW, tok.range));
        self.parse_nested_stmt_list(EXCEPT_KW, &[FINALLY_KW, END_KW]);
        if !self.closing_all {
            match self.current() {
                EXCEPT_KW => self.parse_except_block(),
                FINALLY_KW => {
                    self.start_node(FINALLY_BLOCK);
                    self.bump(); // finally
                    self.parse_nested_stmt_list(END_KW, &[]);
                    self.finish_node();
                }
                _ => {
                    // Only `end` reaches here (`try X; end`): report the missing `except` without a fix
                    let msg = format!(
                        "expected `except`, found {}",
                        self.found_text(self.current_tok())
                    );
                    self.supply_diag(Code::E(400), msg, None);
                }
            }
        }
        self.open_blocks.pop();
        if self.at(END_KW) {
            self.bump();
        }
        self.finish_node();
    }

    /// `CaseStmt` (`docs/spec/semantics.md` 4.10). The body of each arm and the `else` part count
    /// toward the nesting depth.
    fn parse_case_stmt(&mut self) {
        self.start_node(CASE_STMT);
        let tok = self.current_tok();
        self.bump(); // case
        self.parse_expr_or_missing(&[OF_KW, COLON]);
        if !self.at(OF_KW) && can_start_expr(self.current()) {
            // `case X 1: …`: the first label follows
            self.supply("of");
        } else {
            self.expect(OF_KW, &[], &[OF_KW, COLON]);
        }
        self.open_blocks.push((CASE_KW, tok.range));
        if matches!(self.current(), END_KW | ELSE_KW) {
            // A `case` needs at least one arm
            self.supply_diag(Code::E(403), "expected a case label".into(), None);
        }
        loop {
            if self.closing_all {
                break;
            }
            match self.current() {
                END_KW => break,
                ELSE_KW => {
                    self.start_node(CASE_ELSE);
                    self.bump(); // else
                    self.parse_nested_stmt_list(END_KW, &[]);
                    self.finish_node();
                    break;
                }
                SEMICOLON => self.bump(),
                EOF | DOT => {
                    self.unclosed_block(END_KW);
                    break;
                }
                IDENT
                    if self.at_ident("otherwise")
                        && !matches!(self.nth(1), COLON | COMMA | DOTDOT) =>
                {
                    self.case_otherwise();
                    break;
                }
                IDENT if self.case_stray_statement() => {
                    // A second statement in an arm (`1: A; B;`)
                    let tok = self.current_tok();
                    let msg = format!("expected `end`, found {}", self.found_text(tok));
                    self.error_at(Code::E(400), msg, tok.range).notes.push(
                        "an arm of a `case` statement has one statement; put several statements in `begin … end`"
                            .into(),
                    );
                    self.start_node(ERROR_NODE);
                    self.parse_statement_or_recover(true);
                    self.finish_node();
                }
                cur if can_start_expr(cur) || self.pending_has_lex_error() => {
                    self.parse_case_arm();
                    if self.closing_all {
                        break;
                    }
                    if !self.at(SEMICOLON)
                        && !matches!(self.current(), END_KW | ELSE_KW | EOF | DOT)
                        && can_start_expr(self.current())
                    {
                        // `1: A 2: B`: the `;` between arms is supplied
                        self.supply(";");
                    }
                }
                UNTIL_KW | EXCEPT_KW | FINALLY_KW => {
                    // The closer of an enclosing statement: the `end` of the `case` is missing
                    self.supply("end");
                    break;
                }
                _ => {
                    let tok = self.current_tok();
                    if !self.pending_has_lex_error() {
                        let msg = format!("expected `end`, found {}", self.found_text(tok));
                        self.error_at(Code::E(400), msg, tok.range);
                    }
                    self.start_node(ERROR_NODE);
                    let before = self.pos;
                    if !self.parse_statement_or_recover(true) && self.pos == before {
                        self.bump();
                    }
                    self.finish_node();
                }
            }
        }
        self.open_blocks.pop();
        if self.at(END_KW) {
            self.bump();
        }
        self.finish_node();
    }

    /// Whether the tokens from the current one read as a statement rather than the labels of an
    /// arm: no `:` at depth 0 before the end of the statement (`:=`, `;`, `end`, `else`, ...).
    fn case_stray_statement(&self) -> bool {
        let mut depth = 0usize;
        for tok in &self.tokens[self.index_of_nth(0)..] {
            let k = tok.kind;
            if k.is_skipped_by_parser() {
                continue;
            }
            match k {
                L_PAREN | L_BRACK => depth += 1,
                R_PAREN | R_BRACK => depth = depth.saturating_sub(1),
                COLON if depth == 0 => return false,
                ASSIGN if depth == 0 => return true,
                // A qualified name (`TColor.Red`); the `.` that ends the program is followed by EOF
                DOT => {}
                _ if is_sync(k) => return true,
                _ => {}
            }
        }
        true
    }

    /// `CaseArm = CaseLabel {"," CaseLabel} ":" Statement`.
    fn parse_case_arm(&mut self) {
        self.start_node(CASE_ARM);
        loop {
            self.start_node(CASE_LABEL);
            self.parse_expr_or_missing(&[DOTDOT, COLON, COMMA, OF_KW]);
            if self.at(DOTDOT) {
                self.bump();
                self.parse_expr_or_missing(&[COLON, COMMA, OF_KW]);
            }
            self.finish_node();
            if self.at(COMMA) {
                self.bump();
                continue;
            }
            break;
        }
        if self.expect(COLON, &[IDENT], &[COLON]) || !matches!(self.current(), SEMICOLON) {
            self.parse_body_stmt();
        }
        self.finish_node();
    }

    /// `otherwise` (FPC) in place of `else`: E0400 with a fix to `else`, then the statements are
    /// read as the `else` part (`docs/spec/semantics.md` 4.10).
    fn case_otherwise(&mut self) {
        let tok = self.current_tok();
        let d = Diagnostic::error(
            Code::E(400),
            "expected `else`, found `otherwise`",
            Stage::Parser,
        )
        .with_primary(self.span(tok.range), "")
        .with_note("Puy writes the default part of a `case` statement with `else`")
        .with_fix(Fix::safe(
            "replace `otherwise` with `else`",
            vec![TextEdit::replace(self.file, tok.range, "else")],
        ));
        self.push_diag(d);
        self.start_node(CASE_ELSE);
        self.start_node(ERROR_NODE);
        self.bump(); // otherwise
        self.finish_node();
        self.parse_nested_stmt_list(END_KW, &[]);
        self.finish_node();
    }

    /// A `StmtList` one nesting level deeper (the bodies of `try`).
    fn parse_nested_stmt_list(&mut self, closer: SyntaxKind, stops: &[SyntaxKind]) {
        if self.enter() {
            self.parse_stmt_list_in(closer, stops);
            self.leave();
        } else {
            while !self.at_eof() && !self.at(closer) && !stops.contains(&self.current()) {
                recovery::skip_nested_statement(self);
                if self.at(SEMICOLON) {
                    self.bump();
                }
            }
        }
    }

    /// `"except" ExceptBlock`: handlers if the first token is `on`, otherwise a statement list.
    fn parse_except_block(&mut self) {
        self.start_node(EXCEPT_BLOCK);
        self.bump(); // except
        if self.at_ident("on") {
            loop {
                if self.closing_all {
                    break;
                }
                if self.at_ident("on") {
                    self.parse_exception_handler();
                    if self.at(SEMICOLON) {
                        self.bump();
                    } else if self.at_ident("on") {
                        // `on X do A on Y do B`: the `;` between handlers is supplied
                        self.supply(";");
                    }
                    continue;
                }
                match self.current() {
                    END_KW | FINALLY_KW => break,
                    EOF | DOT => {
                        self.unclosed_block(END_KW);
                        break;
                    }
                    ELSE_KW => {
                        self.start_node(HANDLER_ELSE);
                        self.bump(); // else
                        self.parse_nested_stmt_list(END_KW, &[FINALLY_KW]);
                        self.finish_node();
                        break;
                    }
                    SEMICOLON => self.bump(),
                    _ => {
                        // A statement mixed into the handlers (`docs/spec/exceptions.md` 4)
                        let tok = self.current_tok();
                        if !self.pending_has_lex_error() {
                            let msg = format!("expected `on`, found {}", self.found_text(tok));
                            self.error_at(Code::E(400), msg, tok.range);
                        }
                        self.start_node(ERROR_NODE);
                        let before = self.pos;
                        if !self.parse_statement_or_recover(true) && self.pos == before {
                            self.bump();
                        }
                        self.finish_node();
                    }
                }
            }
        } else {
            self.parse_nested_stmt_list(END_KW, &[FINALLY_KW]);
        }
        self.finish_node();
        if self.at(FINALLY_KW) && !self.closing_all {
            // `try..except..finally..end` (`docs/spec/exceptions.md` 4)
            let tok = self.current_tok();
            let msg = format!("expected `end`, found {}", self.found_text(tok));
            self.error_at(Code::E(400), msg, tok.range).notes.push(
                "to use both, put a `try..except` statement inside a `try..finally` statement"
                    .into(),
            );
            self.start_node(ERROR_NODE);
            self.bump(); // finally
            self.parse_nested_stmt_list(END_KW, &[]);
            self.finish_node();
        }
    }

    /// `Handler = "on" [IDENT ":"] TypeRef "do" [Statement]`.
    fn parse_exception_handler(&mut self) {
        self.start_node(EXCEPTION_HANDLER);
        self.bump_as(ON_KW);
        if self.at(IDENT) && self.nth(1) == COLON {
            self.bump();
            self.bump(); // :
        }
        if matches!(self.current(), IDENT | STRING_KW) {
            self.parse_type_ref(&[DO_KW]);
        } else {
            self.supply_diag(Code::E(404), "expected a type".into(), None);
        }
        if self.expect(
            DO_KW,
            &[
                IDENT, BEGIN_KW, IF_KW, WHILE_KW, REPEAT_KW, FOR_KW, VAR_KW, CONST_KW,
            ],
            &[DO_KW],
        ) || !matches!(self.current(), SEMICOLON | END_KW | ELSE_KW)
        {
            self.check_empty_statement("do");
            self.parse_body_stmt();
        }
        self.finish_node();
    }

    /// Assignment or expression statement.
    fn parse_simple_stmt(&mut self) {
        // When the start of a statement is a fill-in for a lexical error (`é := 1;`, `é(1);`), put the hole inside the
        // statement node (`grammar.md` chapter 3; sema gives it the error type so E0707 / E0402 do not cascade)
        let hole_call = self.pending_has_lex_error() && self.at(L_PAREN);
        let cp = if hole_call || self.lex_hole_wanted() {
            self.checkpoint_keeping_lex_error()
        } else {
            self.checkpoint()
        };
        let start = self.current_tok().range.start();
        let shape = if hole_call {
            // An argument list right after a lexical error (`é(1);`) is read as a call of the hole
            self.lex_error_hole();
            self.start_node_at(cp, CALL_EXPR);
            self.parse_arg_list(&[]);
            self.finish_node();
            ExprShape::Callable
        } else {
            self.parse_expr_or_missing(&[ASSIGN])
        };
        if self.at(ASSIGN) {
            self.start_node_at(cp, ASSIGN_STMT);
            self.bump();
            self.parse_expr_or_missing(&[]);
            self.finish_node();
            return;
        }
        self.start_node_at(cp, EXPR_STMT);
        self.finish_node();
        if matches!(shape, ExprShape::NotCallable) {
            let range = TextRange::new(start, self.last_end.into());
            self.error_at(Code::E(402), "expected a statement", range);
        }
    }

    fn parse_inline_var_decl(&mut self) {
        self.start_node(INLINE_VAR_DECL);
        let var_tok = self.current_tok();
        self.bump(); // var
        self.parse_attribute_lists();
        let mut has_type = false;
        let mut has_init = false;
        let count = self.parse_names(true);
        if self.at(COLON) {
            self.bump();
            self.parse_type_spec(&[ASSIGN, SEMICOLON], TypeCtx::Decl);
            has_type = true;
        }
        if self.at(ASSIGN) {
            let assign = self.current_tok();
            self.bump();
            self.parse_init_value(has_type);
            has_init = true;
            if count > 1 {
                self.several_names_with_init(assign);
            }
        } else if self.at(EQ) {
            // `var X: T = 1` is a VarSection in a script, but what reaches here is `var X = 1`
            let tok = self.current_tok();
            let msg = format!("expected `:=`, found {}", self.found_text(tok));
            self.error_at(Code::E(400), msg, tok.range);
            self.skip_until(None, &[]);
        }
        if !has_type && !has_init {
            let range = TextRange::new(var_tok.range.start(), self.last_end.into());
            self.error_at(
                Code::E(721),
                "inline variable needs a type or an initial value",
                range,
            );
        }
        self.finish_node();
    }

    fn parse_inline_const_decl(&mut self) {
        self.start_node(INLINE_CONST_DECL);
        self.bump(); // const
        if self.at(IDENT) {
            self.bump();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        let typed = self.at(COLON);
        if typed {
            self.bump();
            self.parse_type_spec(&[EQ, SEMICOLON], TypeCtx::Decl);
        }
        if self.expect(EQ, &[], &[])
            || can_start_expr(self.current())
            || self.pending_has_lex_error()
        {
            self.parse_init_value(typed);
        }
        self.finish_node();
    }

    /// `;` right after `then` / `else` / `do` (W0018).
    fn check_empty_statement(&mut self, after: &str) {
        if self.at(SEMICOLON) {
            let tok = self.current_tok();
            let d = Diagnostic::warning(
                Code::W(18),
                format!("empty statement after `{after}`"),
                Stage::Parser,
            )
            .with_primary(self.span(tok.range), "")
            .with_note(format!(
                "write a statement after `{after}`, or `begin end` if the body is meant to be empty"
            ));
            self.push_diag(d);
        }
    }

    /// Body statement (after `then` / `do` / `else`). Counts toward nesting.
    fn parse_body_stmt(&mut self) {
        if matches!(
            self.current(),
            SEMICOLON | END_KW | UNTIL_KW | ELSE_KW | EOF | DOT
        ) {
            return;
        }
        if !self.enter() {
            recovery::skip_nested_statement(self);
            return;
        }
        self.parse_statement_or_recover(false);
        self.leave();
    }

    fn parse_if_stmt(&mut self, at_list_level: bool) {
        self.start_node(IF_STMT);
        self.bump(); // if
        self.parse_condition(THEN_KW);
        if self.expect(
            THEN_KW,
            &[
                IDENT, BEGIN_KW, IF_KW, WHILE_KW, REPEAT_KW, FOR_KW, VAR_KW, CONST_KW,
            ],
            &[THEN_KW],
        ) || true
        {
            self.check_empty_statement("then");
            self.parse_body_stmt();
        }
        if self.at(ELSE_KW) {
            self.parse_else_branch();
        } else if at_list_level && self.at(SEMICOLON) && self.nth(1) == ELSE_KW {
            let semi = self.current_tok();
            let d = Diagnostic::error(
                Code::E(410),
                "`;` is not allowed before `else`",
                Stage::Parser,
            )
            .with_primary(self.span(semi.range), "")
            .with_fix(Fix::safe(
                "remove `;`",
                vec![TextEdit::delete(
                    self.file,
                    crate::diagnostics::deletion_range(self.bytes, semi.range),
                )],
            ));
            self.push_diag(d);
            self.bump(); // ; (stray token inside IF_STMT)
            self.parse_else_branch();
        }
        self.finish_node();
    }

    fn parse_else_branch(&mut self) {
        self.start_node(ELSE_BRANCH);
        self.bump(); // else
        self.check_empty_statement("else");
        if self.at(IF_KW) {
            // A chain of else if is not counted
            self.parse_if_stmt(false);
        } else {
            self.parse_body_stmt();
        }
        self.finish_node();
    }

    /// Condition expression (`if` / `while` / `until`). `terminator` is the context's synchronizing token.
    fn parse_condition(&mut self, terminator: SyntaxKind) {
        self.parse_expr_or_missing(&[terminator]);
    }

    fn parse_while_stmt(&mut self) {
        self.start_node(WHILE_STMT);
        self.bump(); // while
        self.parse_condition(DO_KW);
        self.expect(
            DO_KW,
            &[
                IDENT, BEGIN_KW, IF_KW, WHILE_KW, REPEAT_KW, FOR_KW, VAR_KW, CONST_KW,
            ],
            &[DO_KW],
        );
        self.check_empty_statement("do");
        self.parse_body_stmt();
        self.finish_node();
    }

    fn parse_repeat_stmt(&mut self) {
        self.start_node(REPEAT_STMT);
        let tok = self.current_tok();
        self.bump(); // repeat
        self.open_blocks.push((REPEAT_KW, tok.range));
        if self.enter() {
            self.parse_stmt_list(UNTIL_KW);
            self.leave();
        } else {
            recovery::skip_statement(self);
        }
        self.open_blocks.pop();
        if self.at(UNTIL_KW) {
            self.bump();
            self.parse_condition(SEMICOLON);
        }
        self.finish_node();
    }

    fn parse_for_stmt(&mut self) {
        self.start_node(FOR_STMT);
        self.bump(); // for
        self.start_node(FOR_VAR);
        if self.at(VAR_KW) {
            self.bump();
            if self.at(L_BRACK) {
                // `for var [weak] I` (`docs/spec/attributes.md` 1.2)
                self.attributes_not_allowed_here();
            }
            if self.at(IDENT) {
                self.bump();
            } else {
                self.supply_diag(Code::E(405), "expected an identifier".into(), None);
            }
            if self.at(COLON) {
                self.bump();
                self.parse_type_spec(&[ASSIGN, IN_KW, DO_KW], TypeCtx::NameOnly);
            }
        } else if self.at(IDENT) {
            self.bump();
        } else {
            self.supply_diag(Code::E(405), "expected an identifier".into(), None);
        }
        self.finish_node();
        if self.at(IN_KW) {
            // `for X in C` (`docs/spec/types.md` chapter 5)
            self.bump();
            self.parse_expr_or_missing(&[DO_KW]);
        } else {
            if self.expect(ASSIGN, &[], &[DO_KW, TO_KW, DOWNTO_KW])
                || can_start_expr(self.current())
                || self.pending_has_lex_error()
            {
                self.parse_expr_or_missing(&[TO_KW, DOWNTO_KW, DO_KW]);
            }
            if self.at(TO_KW) || self.at(DOWNTO_KW) {
                self.bump();
                self.parse_expr_or_missing(&[DO_KW]);
            } else {
                self.expect(TO_KW, &[], &[DO_KW]);
                if can_start_expr(self.current()) {
                    self.parse_expr_or_missing(&[DO_KW]);
                }
            }
        }
        self.expect(
            DO_KW,
            &[
                IDENT, BEGIN_KW, IF_KW, WHILE_KW, REPEAT_KW, FOR_KW, VAR_KW, CONST_KW,
            ],
            &[DO_KW],
        );
        self.check_empty_statement("do");
        self.parse_body_stmt();
        self.finish_node();
    }

    // ---- Expressions ----

    /// Reads an expression. If there is no expression start, E0403 (or a fill-in for a lexical error).
    /// `extra_sync` is the context's synchronizing tokens. Returns the shape of the expression (for statement checks).
    fn parse_expr_or_missing(&mut self, extra_sync: &[SyntaxKind]) -> ExprShape {
        if self.lex_hole_wanted() {
            self.lex_error_hole();
            // If a binary operator follows, continue with the hole as the left operand
            if binary_prec(self.current()).is_some() {
                // A BINARY_EXPR wrapping the hole cannot be built (there is no checkpoint before the hole),
                // so place the operator and right operand as they are
                let cp = self.checkpoint();
                let _ = cp;
                while let Some(prec) = binary_prec(self.current()) {
                    self.bump();
                    if can_start_expr(self.current()) {
                        self.parse_expr(prec + 1, extra_sync);
                    } else {
                        break;
                    }
                }
            }
            return ExprShape::Hole;
        }
        if can_start_expr(self.current()) {
            return self.parse_expr(1, extra_sync);
        }
        if self.at_anonymous_method() {
            self.parse_anon_routine();
            return ExprShape::NotCallable;
        }
        let cur = self.current();
        if is_sync(cur)
            || extra_sync.contains(&cur)
            || matches!(
                cur,
                R_PAREN
                    | R_BRACK
                    | COMMA
                    | COLON
                    | THEN_KW
                    | DO_KW
                    | OF_KW
                    | TO_KW
                    | DOWNTO_KW
                    | ASSIGN
            )
        {
            self.supply_diag(Code::E(403), "expected an expression".into(), None);
        } else {
            let tok = self.current_tok();
            self.error_at(Code::E(403), "expected an expression", tok.range);
            self.skip_until(None, extra_sync);
        }
        ExprShape::Hole
    }

    fn parse_expr(&mut self, min_prec: u8, extra_sync: &[SyntaxKind]) -> ExprShape {
        let cp = self.checkpoint();
        let mut shape = self.parse_unary(extra_sync);
        while let Some(prec) = binary_prec(self.current()) {
            if prec < min_prec {
                break;
            }
            self.start_node_at(cp, BINARY_EXPR);
            self.bump();
            if !self.enter() {
                recovery::skip_expr(self, extra_sync);
                self.finish_node();
                return ExprShape::NotCallable;
            }
            if self.lex_hole_wanted() {
                self.lex_error_hole();
            } else if can_start_expr(self.current()) {
                self.parse_expr(prec + 1, extra_sync);
            } else {
                self.supply_diag(Code::E(403), "expected an expression".into(), None);
            }
            self.leave();
            self.finish_node();
            shape = ExprShape::NotCallable;
        }
        shape
    }

    fn parse_unary(&mut self, extra_sync: &[SyntaxKind]) -> ExprShape {
        match self.current() {
            NOT_KW | MINUS | PLUS | AT => {
                let tok = self.current_tok();
                self.start_node(UNARY_EXPR);
                self.bump();
                if tok.kind == AT {
                    self.error_at(Code::E(3004), "`@` is not supported in Puy", tok.range)
                        .notes
                        .push("use a class, a dynamic array or a `var` parameter instead".into());
                }
                if self.enter() {
                    if self.lex_hole_wanted() {
                        self.lex_error_hole();
                    } else if can_start_expr(self.current()) {
                        self.parse_unary(extra_sync);
                    } else {
                        self.supply_diag(Code::E(403), "expected an expression".into(), None);
                    }
                    self.leave();
                } else {
                    recovery::skip_expr(self, extra_sync);
                }
                self.finish_node();
                ExprShape::NotCallable
            }
            _ => self.parse_postfix(extra_sync),
        }
    }

    /// One item of an index: an expression, or a slice `[L] ".." [H]` wrapped in `SLICE`
    /// (`docs/spec/types.md` 8.7).
    fn parse_index_item(&mut self) {
        let cp = self.checkpoint();
        if !self.at(DOTDOT) {
            self.parse_expr_or_missing(&[R_BRACK, COMMA, DOTDOT]);
            if !self.at(DOTDOT) {
                return;
            }
        }
        self.start_node_at(cp, SLICE);
        self.bump(); // ..
        // The upper bound may be left out (`X[L..]`); a token that cannot start one is left to
        // the closing `]`
        if can_start_expr(self.current()) || self.lex_hole_wanted() {
            self.parse_expr_or_missing(&[R_BRACK, COMMA]);
        }
        self.finish_node();
    }

    fn parse_postfix(&mut self, extra_sync: &[SyntaxKind]) -> ExprShape {
        let cp = self.checkpoint();
        let mut shape = self.parse_primary(extra_sync);
        loop {
            match self.current() {
                L_PAREN => {
                    self.start_node_at(cp, CALL_EXPR);
                    self.parse_arg_list(extra_sync);
                    self.finish_node();
                    shape = ExprShape::Callable;
                }
                L_BRACK => {
                    self.start_node_at(cp, INDEX_EXPR);
                    self.bump();
                    if self.enter() {
                        loop {
                            self.parse_index_item();
                            if self.at(COMMA) {
                                self.bump();
                                continue;
                            }
                            break;
                        }
                        self.leave();
                    } else {
                        recovery::skip_expr(self, &[R_BRACK]);
                    }
                    self.expect(R_BRACK, &[], &[R_BRACK, R_PAREN, COMMA]);
                    self.finish_node();
                    shape = ExprShape::NotCallable;
                }
                DOT if self.nth(1) == IDENT => {
                    self.start_node_at(cp, FIELD_EXPR);
                    self.bump();
                    self.bump();
                    if self.at_expr_type_args() {
                        self.parse_expr_type_args();
                    }
                    self.finish_node();
                    shape = ExprShape::Callable;
                }
                DOT if !matches!(self.nth(1), EOF)
                    && !is_sync(self.nth(1))
                    && !matches!(self.nth(1), R_PAREN | COMMA | R_BRACK) =>
                {
                    self.start_node_at(cp, FIELD_EXPR);
                    self.bump();
                    self.supply_diag(Code::E(405), "expected an identifier".into(), None);
                    self.finish_node();
                    shape = ExprShape::NotCallable;
                }
                CARET => {
                    let tok = self.current_tok();
                    self.start_node_at(cp, DEREF_EXPR);
                    self.bump();
                    self.finish_node();
                    self.error_at(Code::E(3004), "`^` is not supported in Puy", tok.range)
                        .notes
                        .push("use a class, a dynamic array or a `var` parameter instead".into());
                    shape = ExprShape::NotCallable;
                }
                _ => break,
            }
        }
        shape
    }

    fn parse_arg_list(&mut self, extra_sync: &[SyntaxKind]) {
        self.start_node(ARG_LIST);
        self.bump(); // (
        // If a lexical error follows `(` right away (`Chr(0x3042)`), read it as a fill-in argument rather than zero
        // arguments (`parse_expr_or_missing` creates an `ERROR` node inside `ARG`)
        if !self.at(R_PAREN) || self.pending_has_lex_error() {
            if self.enter() {
                loop {
                    self.start_node_keeping_lex_error(ARG);
                    self.parse_expr_or_missing(&[R_PAREN, COMMA, COLON]);
                    while self.at(COLON) {
                        self.bump();
                        self.parse_expr_or_missing(&[R_PAREN, COMMA, COLON]);
                    }
                    self.finish_node();
                    if self.at(COMMA) {
                        self.bump();
                        continue;
                    }
                    break;
                }
                self.leave();
            } else {
                recovery::skip_expr(self, &[R_PAREN]);
            }
        }
        let _ = extra_sync;
        self.expect(R_PAREN, &[], &[R_PAREN, SEMICOLON, COMMA]);
        self.finish_node();
    }

    fn parse_primary(&mut self, extra_sync: &[SyntaxKind]) -> ExprShape {
        match self.current() {
            IDENT => {
                self.start_node(NAME_REF);
                self.bump();
                if self.at_expr_type_args() {
                    self.parse_expr_type_args();
                }
                self.finish_node();
                ExprShape::Callable
            }
            STRING_KW => {
                self.start_node(NAME_REF);
                self.bump();
                self.finish_node();
                ExprShape::Callable
            }
            INT_LIT | FLOAT_LIT | STRING_LIT => {
                self.start_node(LITERAL);
                self.bump();
                self.finish_node();
                ExprShape::NotCallable
            }
            NIL_KW => {
                self.start_node(NIL_EXPR);
                self.bump();
                self.finish_node();
                ExprShape::NotCallable
            }
            INHERITED_KW => {
                self.start_node(INHERITED_EXPR);
                self.bump();
                if self.at(IDENT) {
                    self.bump();
                }
                self.finish_node();
                ExprShape::Callable
            }
            L_PAREN => {
                self.start_node(PAREN_EXPR);
                self.bump();
                if self.enter() {
                    self.parse_expr_or_missing(&[R_PAREN]);
                    self.leave();
                } else {
                    recovery::skip_expr(self, &[R_PAREN]);
                }
                self.expect(R_PAREN, &[], &[R_PAREN, SEMICOLON, COMMA]);
                self.finish_node();
                ExprShape::NotCallable
            }
            L_BRACK => {
                // An array constructor (`docs/spec/types.md` chapter 4); a range `L..H` is read for
                // set constructors (M2b)
                self.start_node(ARRAY_CTOR);
                self.bump(); // [
                if !self.at(R_BRACK) {
                    if self.enter() {
                        loop {
                            let cp = self.checkpoint();
                            self.parse_expr_or_missing(&[R_BRACK, COMMA, DOTDOT]);
                            if self.at(DOTDOT) {
                                self.start_node_at(cp, INDEX_RANGE);
                                self.bump();
                                self.parse_expr_or_missing(&[R_BRACK, COMMA]);
                                self.finish_node();
                            }
                            if self.at(COMMA) {
                                self.bump();
                                continue;
                            }
                            break;
                        }
                        self.leave();
                    } else {
                        recovery::skip_expr(self, &[R_BRACK]);
                    }
                }
                let _ = extra_sync;
                self.expect(R_BRACK, &[], &[R_BRACK, R_PAREN, COMMA, SEMICOLON]);
                self.finish_node();
                ExprShape::NotCallable
            }
            _ => {
                // Unreachable (the caller checks can_start_expr)
                self.supply_diag(Code::E(403), "expected an expression".into(), None);
                ExprShape::Hole
            }
        }
    }

    /// Whether the `<` here, right after a name in an expression, starts type arguments rather
    /// than a comparison (`docs/spec/grammar.md` 1.5): the tokens up to the matching `>` have the
    /// form of `TypeArgs`, and the token after it is one that cannot start the right operand of a
    /// comparison.
    fn at_expr_type_args(&self) -> bool {
        if !self.at(LT) {
            return false;
        }
        match self.scan_type_args(self.index_of_nth(0)) {
            Some(after) => follows_type_args(self.tokens[after].kind),
            None => false,
        }
    }

    /// Checks that the tokens from the `<` at `start` have the form of `TypeArgs` (names,
    /// `string`, `.`, `,` and nested `<` `>`), and returns the index of the first token after the
    /// matching `>`. Trivia inside is skipped; a lexical error makes the form fail (the tokens
    /// are then read as a comparison).
    fn scan_type_args(&self, start: usize) -> Option<usize> {
        #[derive(Clone, Copy)]
        enum State {
            /// At the start of a type argument.
            Arg,
            /// After a name (a `.`, a nested `<`, a `,` or a `>` may follow).
            Name,
            /// After `.` (a name must follow).
            Dot,
            /// After a whole type argument (a `,` or a `>` may follow).
            Done,
            /// After the `>` closing nested type arguments (a `.`, a `,` or a `>` may follow:
            /// `TList<Integer>.TEnumerator`).
            Closed,
        }
        let mut i = start;
        let mut depth = 0usize;
        let mut state = State::Arg;
        let mut first = true;
        loop {
            let k = self.tokens[i].kind;
            if k == ERROR {
                return None;
            }
            if k.is_trivia() {
                i += 1;
                continue;
            }
            if first {
                debug_assert_eq!(k, LT);
                first = false;
                depth = 1;
                i += 1;
                continue;
            }
            state = match (state, k) {
                (State::Arg, IDENT) | (State::Dot, IDENT) => State::Name,
                (State::Arg, STRING_KW) => State::Done,
                (State::Name | State::Closed, DOT) => State::Dot,
                (State::Name, LT) => {
                    depth += 1;
                    State::Arg
                }
                (State::Name | State::Done | State::Closed, COMMA) => State::Arg,
                (State::Name | State::Done | State::Closed, GT) => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(self.index_after(i));
                    }
                    State::Closed
                }
                _ => return None,
            };
            i += 1;
        }
    }

    /// Index of the first token after the token at `i` that the parser does not skip.
    fn index_after(&self, i: usize) -> usize {
        let mut j = i + 1;
        while self.tokens[j].kind != EOF && self.tokens[j].kind.is_skipped_by_parser() {
            j += 1;
        }
        j
    }

    /// `TYPE_ARGS` in an expression. [`Self::at_expr_type_args`] has checked the form, so this
    /// reads it without diagnostics; nested type arguments are `GENERIC_TYPE_REF` and
    /// `NESTED_TYPE_REF` (the forms in type positions), read with a stack rather than recursion.
    fn parse_expr_type_args(&mut self) {
        self.start_node(TYPE_ARGS);
        self.bump(); // <
        // Where each node open inside `TYPE_ARGS` starts (a `GENERIC_TYPE_REF`, or a
        // `NESTED_TYPE_REF` whose last name has type arguments), innermost last
        let mut open = Vec::new();
        loop {
            // One type argument
            if self.at(STRING_KW) {
                self.start_node(TYPE_REF);
                self.bump();
                self.finish_node();
            } else {
                let cp = self.checkpoint();
                self.start_node(QUALIFIED_NAME);
                self.bump(); // IDENT
                while self.at(DOT) {
                    self.bump();
                    self.bump(); // IDENT
                }
                self.finish_node();
                if self.at(LT) {
                    self.start_node_at(cp, GENERIC_TYPE_REF);
                    self.bump();
                    open.push(cp);
                    continue;
                }
                self.start_node_at(cp, TYPE_REF);
                self.finish_node();
            }
            // After a type argument: `,`, or the `>` closing one or more lists, each closed one
            // perhaps followed by the names of a nested type (`TList<Integer>.TEnumerator`)
            loop {
                if self.at(COMMA) {
                    self.bump();
                    break;
                }
                debug_assert_eq!(self.current(), GT);
                self.bump();
                self.finish_node();
                let Some(cp) = open.pop() else {
                    return;
                };
                let mut args_follow = false;
                while self.at(DOT) {
                    self.start_node_at(cp, NESTED_TYPE_REF);
                    self.bump(); // .
                    self.start_node(QUALIFIED_NAME);
                    self.bump(); // IDENT
                    while self.at(DOT) {
                        self.bump();
                        self.bump(); // IDENT
                    }
                    self.finish_node();
                    if self.at(LT) {
                        self.bump();
                        open.push(cp);
                        args_follow = true;
                        break;
                    }
                    self.finish_node();
                }
                if args_follow {
                    break;
                }
            }
        }
    }

    /// Whether an anonymous method starts here (`docs/spec/objects.md` 9.6): `procedure` /
    /// `function` followed by what can follow it only there (a routine declaration has its name
    /// next): its parameters, its result type, or the start of its declarations or body.
    fn at_anonymous_method(&self) -> bool {
        matches!(self.current(), PROCEDURE_KW | FUNCTION_KW)
            && matches!(
                self.nth(1),
                BEGIN_KW
                    | L_PAREN
                    | COLON
                    | VAR_KW
                    | CONST_KW
                    | TYPE_KW
                    | LABEL_KW
                    | PROCEDURE_KW
                    | FUNCTION_KW
            )
    }

    /// `AnonRoutine` (`docs/spec/objects.md` 9.1): the heading without a name, then the
    /// `RoutineBody`. A directive written before the body is E0400 (`expected `begin``).
    fn parse_anon_routine(&mut self) {
        self.start_node(ANON_ROUTINE);
        let is_function = self.at(FUNCTION_KW);
        self.bump(); // procedure / function
        if self.at(L_PAREN) {
            self.parse_param_list();
        }
        if is_function
            && (self.expect(COLON, &[IDENT, STRING_KW], &[])
                || self.at(IDENT)
                || self.at(STRING_KW))
        {
            self.start_node(RETURN_TYPE);
            self.parse_type_spec(&[BEGIN_KW, VAR_KW, CONST_KW], TypeCtx::Return);
            self.finish_node();
        }
        if self.routine_depth >= MAX_NESTING {
            self.skip_too_deep_routines();
        } else {
            self.parse_routine_body(false, false);
        }
        self.finish_node();
    }

    // ---- Post-processing after building the tree ----

    fn post_pass(&mut self, root: &SyntaxNode) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        out.extend(self.check_placements(root));
        out.extend(self.check_bodyless(root));
        out.extend(self.check_uses_position(root));
        out
    }

    /// W0005: a directive outside a declaration or statement boundary.
    fn check_placements(&self, root: &SyntaxNode) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        let mut reported_blocks: Vec<TextSize> = Vec::new();
        for (placement, tok) in placed_tokens(root, &self.directives.placements) {
            if at_directive_boundary(&tok) {
                continue;
            }
            match placement {
                Placement::Conditional { block_start } => {
                    if reported_blocks.contains(&block_start) {
                        continue;
                    }
                    reported_blocks.push(block_start);
                    let dir_text = self.directive_text_at(block_start);
                    let d = Diagnostic::warning(
                        Code::W(5),
                        format!(
                            "directive `{dir_text}` is not at a declaration or statement boundary"
                        ),
                        Stage::Parser,
                    )
                    .with_primary(self.span(self.token_range_at(block_start)), "");
                    out.push(d);
                }
                Placement::Switch => {
                    let dir_text = self.directive_text_at(tok.text_range().start());
                    let d = Diagnostic::warning(
                        Code::W(5),
                        format!("directive `{dir_text}` is not at a declaration or statement boundary"),
                        Stage::Parser,
                    )
                    .with_primary(self.span(tok.text_range()), "")
                    .with_note("Puy applies a switch from the next declaration or statement, not from this point");
                    out.push(d);
                }
            }
        }
        out
    }

    fn token_range_at(&self, start: TextSize) -> TextRange {
        self.tokens
            .iter()
            .find(|t| t.range.start() == start)
            .map(|t| t.range)
            .unwrap_or(TextRange::empty(start))
    }

    fn directive_text_at(&self, start: TextSize) -> String {
        let range = self.token_range_at(start);
        let text = &self.bytes[usize::from(range.start())..usize::from(range.end())];
        let text = String::from_utf8_lossy(text);
        let inner = text
            .strip_prefix("{$")
            .and_then(|t| t.strip_suffix('}'))
            .or_else(|| text.strip_prefix("(*$").and_then(|t| t.strip_suffix("*)")))
            .unwrap_or(&text);
        format!("{{${}}}", inner.trim())
    }

    /// E0411: a routine with neither a body nor `forward`.
    fn check_bodyless(&mut self, root: &SyntaxNode) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        let decls = std::mem::take(&mut self.bodyless);
        for b in decls {
            let node = root
                .descendants()
                .find(|n| n.kind() == ROUTINE_DECL && n.text_range().start() == b.range.start());
            let name_text = std::str::from_utf8(
                &self.bytes[usize::from(b.name_range.start())..usize::from(b.name_range.end())],
            )
            .unwrap_or("");
            let mut d = Diagnostic::error(
                Code::E(411),
                format!("routine `{name_text}` has no body"),
                Stage::Parser,
            )
            .with_primary(self.span(b.name_range), "");
            let later_same = node.as_ref().is_some_and(|n| {
                let mut found = false;
                let mut sib = n.next_sibling();
                while let Some(s) = sib {
                    if s.kind() == ROUTINE_DECL
                        && let Some(h) = s.children().find(|c| c.kind() == ROUTINE_HEADER)
                        && let Some(q) = h.children().find(|c| c.kind() == QUALIFIED_NAME)
                        && q.text().to_string().to_ascii_lowercase() == b.name
                    {
                        found = true;
                        break;
                    }
                    sib = s.next_sibling();
                }
                found
            });
            if later_same {
                d = d.with_fix(Fix::safe(
                    "insert `forward;`",
                    vec![TextEdit::insert(self.file, b.insert_at, " forward;")],
                ));
            } else {
                d = d.with_note("write the body, or add `forward;` if the body comes later");
                if b.in_script {
                    d = d.with_note("a body starts with `begin`");
                }
            }
            out.push(d);
        }
        out
    }

    /// E0414: `uses` not at the start.
    fn check_uses_position(&self, root: &SyntaxNode) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        for top in root.children() {
            match top.kind() {
                PROGRAM | SCRIPT => self.check_uses_in(root, &top, &mut out),
                // In a unit, each section has its own leading `uses` (`docs/spec/units.md` chapter 1)
                UNIT => {
                    for sec in top
                        .children()
                        .filter(|n| matches!(n.kind(), INTERFACE_SECTION | IMPLEMENTATION_SECTION))
                    {
                        self.check_uses_in(root, &sec, &mut out);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// E0414 for the `uses` clauses of one container (a program, a script, or a section of a unit).
    fn check_uses_in(&self, root: &SyntaxNode, container: &SyntaxNode, out: &mut Vec<Diagnostic>) {
        let uses: Vec<SyntaxNode> = container
            .children()
            .filter(|n| n.kind() == USES_CLAUSE)
            .collect();
        if uses.is_empty() {
            return;
        }
        // The leading uses: in PROGRAM, right after PROGRAM_HEADER; in SCRIPT, the first child
        let first_ok = {
            let first_node = container.children().find(|n| n.kind() != PROGRAM_HEADER);
            first_node.as_ref().is_some_and(|n| n.kind() == USES_CLAUSE)
        };
        let (head, rest): (Option<&SyntaxNode>, &[SyntaxNode]) = if first_ok {
            (Some(&uses[0]), &uses[1..])
        } else {
            (None, &uses[..])
        };
        for u in rest {
            let uses_kw = u.first_token().unwrap();
            let mut d = Diagnostic::error(
                Code::E(414),
                "`uses` must come before declarations and statements",
                Stage::Parser,
            )
            .with_primary(self.span(uses_kw.text_range()), "");
            let head_semi_supplied =
                head.is_some_and(|h| h.last_token().is_some_and(|t| t.kind() != SEMICOLON));
            let in_block = self.directives.in_conditional_block(u.text_range().start());
            let insert_pos = match head {
                Some(h) => h
                    .last_token()
                    .map(|t| t.text_range().start())
                    .unwrap_or(h.text_range().end()),
                None => match container.kind() {
                    PROGRAM => container
                        .children()
                        .find(|n| n.kind() == PROGRAM_HEADER)
                        .map(|h| h.text_range().end())
                        .unwrap_or(container.text_range().start()),
                    // Right after the section's reserved word
                    INTERFACE_SECTION | IMPLEMENTATION_SECTION => container
                        .first_token()
                        .map(|t| t.text_range().end())
                        .unwrap_or(container.text_range().start()),
                    _ => self.script_uses_insert_pos(root),
                },
            };
            let insert_in_block = self.directives.in_conditional_block(insert_pos);
            if let Some(h) = head {
                d = d.with_secondary(
                    self.span(h.first_token().unwrap().text_range()),
                    "first `uses` here",
                );
            }
            if head_semi_supplied || in_block || insert_in_block {
                d = d.with_note(
                    "`uses` is only read at the start of the file; move the items there",
                );
            } else {
                // Spelling of the item
                let existing: Vec<String> = head
                    .map(|h| {
                        h.children()
                            .filter(|c| c.kind() == USES_ITEM)
                            .filter_map(|i| i.children().find(|c| c.kind() == QUALIFIED_NAME))
                            .map(|q| q.text().to_string().to_ascii_lowercase())
                            .collect()
                    })
                    .unwrap_or_default();
                let items: Vec<String> = u
                    .children()
                    .filter(|c| c.kind() == USES_ITEM)
                    .filter(|i| {
                        i.children()
                            .find(|c| c.kind() == QUALIFIED_NAME)
                            .is_none_or(|q| {
                                !existing.contains(&q.text().to_string().to_ascii_lowercase())
                            })
                    })
                    .map(|i| i.text().to_string())
                    .collect();
                let del = crate::diagnostics::deletion_range(self.bytes, u.text_range());
                let mut edits = vec![TextEdit::delete(self.file, del)];
                if !items.is_empty() {
                    let text = if head.is_some() {
                        format!(", {}", items.join(", "))
                    } else if container.kind() != SCRIPT {
                        // Placed on a new line after the `program` heading (same form as inserting `uses` for E0700)
                        format!("\nuses {};", items.join(", "))
                    } else {
                        format!("uses {};\n", items.join(", "))
                    };
                    edits.push(TextEdit::insert(self.file, insert_pos, text));
                }
                edits.sort_by_key(|e| e.range.start());
                d = d.with_fix(Fix::safe("move the items to the first `uses`", edits));
            }
            out.push(d);
        }
    }

    /// Position to insert `uses` in a script (start of the file, after BOM, shebang, and inline metadata).
    fn script_uses_insert_pos(&self, _root: &SyntaxNode) -> TextSize {
        let mut i = 0;
        let mut pos: u32 = 0;
        // Also skip the newline right after each of BOM, shebang, and inline metadata
        while i < self.tokens.len() {
            let t = self.tokens[i];
            let is_header = match t.kind {
                BOM | SHEBANG => true,
                BLOCK_COMMENT => {
                    self.bytes[t.start() as usize..t.end() as usize].starts_with(b"(*! puy")
                }
                _ => false,
            };
            if !is_header {
                break;
            }
            pos = t.end();
            i += 1;
            if let Some(n) = self.tokens.get(i)
                && n.kind == NEWLINE
            {
                pos = n.end();
                i += 1;
            }
        }
        pos.into()
    }
}

/// Where a type is written (which forms `parse_type_spec` accepts; `docs/spec/types.md` chapter 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeCtx {
    /// A variable, constant, field, element or `type` declaration: names and anonymous types.
    Decl,
    /// A parameter: names (and, from M2-13, open arrays).
    Param,
    /// A return type: names only.
    Return,
    /// A `for var` loop variable: names (the M1 rule).
    NameOnly,
}

/// Shape of an expression in statement position (for the E0402 check).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExprShape {
    /// `NAME_REF` / `FIELD_EXPR` / `CALL_EXPR` (may be a procedure call).
    Callable,
    /// Literal, binary/unary, parenthesized, index (cannot be a call).
    NotCallable,
    /// No expression (supplied).
    Hole,
}

/// The directive and inactive tokens of `root` that have a placement, with it, in file order.
/// `placements` is sorted by position. One walk of the tree that skips the nodes ending before
/// the next position, instead of a search from the root for each directive, which is quadratic
/// when many directives are among the children of one node (the statements of a `begin`).
fn placed_tokens(
    root: &SyntaxNode,
    placements: &[(TextSize, Placement)],
) -> Vec<(Placement, crate::syntax::SyntaxToken)> {
    let mut out = Vec::new();
    let mut next = placements.iter().peekable();
    let mut walk = root.preorder_with_tokens();
    while let Some(event) = walk.next() {
        let Some(&&(pos, _)) = next.peek() else {
            break;
        };
        match event {
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Node(n)) if n.text_range().end() <= pos => {
                walk.skip_subtree();
            }
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Token(t)) => {
                let start = t.text_range().start();
                // The positions before this token have no token: none comes later
                while next.next_if(|(p, _)| *p < start).is_some() {}
                if matches!(t.kind(), DIRECTIVE | INACTIVE)
                    && let Some((_, placement)) = next.next_if(|(p, _)| *p == start)
                {
                    out.push((*placement, t));
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether the trivia token `tok` (a directive, an inactive range, a comment) is at a boundary
/// for directives (`docs/spec/directives.md` 3.1): between declarations or statements, where a
/// conditional or switch directive raises no W0005. The formatter takes the markers that turn
/// formatting off at the same positions (`docs/spec/fmt.md` 5.4).
pub fn at_directive_boundary(tok: &crate::syntax::SyntaxToken) -> bool {
    let Some(parent) = tok.parent() else {
        return false;
    };
    match parent.kind() {
        SOURCE_FILE | PROGRAM | SCRIPT | USES_CLAUSE | CONST_SECTION | VAR_SECTION
        | TYPE_SECTION | RESOURCESTRING_SECTION | PARAM_LIST | ROUTINE_DECL | ROUTINE_BODY | COMPOUND_STMT
        // Between the statements of a `try` and the handlers of an `except` block
        // (`docs/spec/directives.md` 3.1)
        | TRY_STMT | EXCEPT_BLOCK | FINALLY_BLOCK | HANDLER_ELSE
        // The statements of the `else` part of a `case`
        | CASE_ELSE
        // Around the sections of a unit and between the declarations of its sections
        // (`docs/spec/directives.md` 3.1)
        | UNIT | INTERFACE_SECTION | IMPLEMENTATION_SECTION | INIT_SECTION | FINAL_SECTION
        | ROUTINE_HEADER_DECL
        // Between the members of a class, interface or helper
        | CLASS_BODY | INTERFACE_BODY => true,
        CLASS_TYPE | INTERFACE_TYPE | HELPER_TYPE => {
            // Before the first member or `end` (`docs/spec/directives.md` 3.1); the body
            // starts at its first member, so the directives before it are here
            let next = tok
                .siblings_with_tokens(rowan::Direction::Next)
                .skip(1)
                .find(|e| !e.kind().is_trivia() && !matches!(e.kind(), DIRECTIVE | INACTIVE));
            next.is_some_and(|e| matches!(e.kind(), CLASS_BODY | INTERFACE_BODY | END_KW))
        }
        CLASS_VAR_SECTION => {
            // Between the fields: after `var`
            let var = parent
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| t.kind() == VAR_KW);
            var.is_some_and(|v| v.text_range().end() <= tok.text_range().start())
        }
        CASE_STMT => {
            // Between the arms: after `of` (`docs/spec/directives.md` 3.1)
            let of = parent
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| t.kind() == OF_KW);
            of.is_some_and(|o| o.text_range().end() <= tok.text_range().start())
        }
        RECORD_TYPE => {
            // Between the fields: after `record` (`docs/spec/types.md` chapter 1)
            let record = parent
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| t.kind() == RECORD_KW);
            record.is_some_and(|r| r.text_range().end() <= tok.text_range().start())
        }
        REPEAT_STMT => {
            // Before `until` counts as between statements
            let until = parent
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| t.kind() == UNTIL_KW);
            until.is_none_or(|u| tok.text_range().start() < u.text_range().start())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
