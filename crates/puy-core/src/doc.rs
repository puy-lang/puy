//! The declarations of the `interface` section of a unit with their documentation comments
//! (`docs/spec/doc-comments.md`), for `puy doc` and `puy api-dump`.
//!
//! Only the front of the compiler runs (lexing, directives, parsing): nothing is resolved, so a
//! unit is read without the units it uses. [`comment`] takes the Markdown of the comments apart,
//! and [`check`] gives the warnings about them (7).

pub(crate) mod check;
pub mod comment;
mod xmldoc;

use crate::diagnostics::{Diagnostic, DiagnosticSink};
use crate::directives::BuildConfig;
use crate::driver::{Front, front};
use crate::source::{FileId, SourceFile, SourceMap, SourceProvider, Span, TextRange};
use crate::syntax::ast::{self, AstNode};
use crate::syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TokenName};
use SyntaxKind::*;

/// A unit as its `interface` section declares it.
#[derive(Debug, Clone, Default)]
pub struct Unit {
    /// The name in its heading.
    pub name: String,
    pub doc: Option<Comment>,
    /// The units its `interface` section uses.
    pub uses: Vec<Use>,
    pub decls: Vec<Decl>,
}

/// An item of `uses`, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub name: String,
    /// The name after `as`.
    pub alias: Option<String>,
}

/// A documentation comment: its lines without `///` and the space after it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comment {
    pub lines: Vec<CommentLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentLine {
    pub text: String,
    /// The whole comment token, with its `///`, in the file of the unit.
    pub range: TextRange,
    pub place: Place,
}

/// A line of a source file (from 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub file: FileId,
    pub line: u32,
}

/// What a declaration declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Const,
    ResourceString,
    Var,
    Type,
    Procedure,
    Function,
    Constructor,
    Destructor,
    Operator,
    Field,
    Property,
    EnumValue,
}

impl Kind {
    /// The name in the JSON (`docs/spec/doc-comments.md` 5).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Const => "const",
            Kind::ResourceString => "resourcestring",
            Kind::Var => "var",
            Kind::Type => "type",
            Kind::Procedure => "procedure",
            Kind::Function => "function",
            Kind::Constructor => "constructor",
            Kind::Destructor => "destructor",
            Kind::Operator => "operator",
            Kind::Field => "field",
            Kind::Property => "property",
            Kind::EnumValue => "enum_value",
        }
    }
}

/// A declaration, or a member of a type.
#[derive(Debug, Clone)]
pub struct Decl {
    pub kind: Kind,
    /// Its names: more than one for `A, B: Integer`.
    pub names: Vec<String>,
    /// The visibility of a member of a class, record or helper (`strict private`).
    pub visibility: Option<&'static str>,
    /// A `class` method, property or variable.
    pub of_class: bool,
    pub attributes: Vec<Attribute>,
    pub doc: Option<Comment>,
    /// For a type declared in full, the comment of its forward declaration (`TFoo = class;`).
    pub forward_doc: Option<Comment>,
    /// The first name, in the file of the unit.
    pub name_range: TextRange,
    /// The declaration on one line without its comments, with the keyword of its section
    /// (`const Max = 10;`). A multi-line string in it keeps its lines. For a type with members, up to them (`type TFoo = class(TObject)`).
    pub text: String,
    /// What closes a type with members (`end;`).
    pub end: Option<String>,
    pub members: Vec<Decl>,
    /// The parameters of a routine, or the indices of a property.
    pub params: Vec<Param>,
    /// The other names `# Parameters` can describe: the type parameters of a routine, the
    /// parameters of a procedural type.
    pub other_params: Vec<String>,
    /// The type of a constant, variable, field or property, or of the result of a routine.
    pub ty: Option<String>,
    /// The value of a constant, or the initial value of a variable.
    pub value: Option<String>,
    /// The directives of a routine (`virtual`, `deprecated 'use Foo'`).
    pub directives: Vec<String>,
    /// Whether a property has `read` and `write`.
    pub accessors: Option<(bool, bool)>,
    pub type_info: Option<TypeInfo>,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    /// The arguments as written.
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    /// `const`, `var` or `out`.
    pub mode: Option<&'static str>,
    pub ty: Option<String>,
    pub default: Option<String>,
}

/// What a type declaration declares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypeInfo {
    /// `class`, `record`, `interface`, `enum`, ... (`docs/spec/doc-comments.md` 5).
    pub form: &'static str,
    pub params: Vec<String>,
    /// The types in parentheses after `class`, `interface` or `helper`.
    pub parents: Vec<String>,
    /// The type a helper is for.
    pub helper_for: Option<String>,
    /// What is after `=`, for a type without members.
    pub definition: Option<String>,
    /// For a class, how its instances are freed. The reader leaves it `None`, as the ancestors
    /// may be in other units: `puy doc` and `puy api-dump` find it.
    pub lifetime: Option<Lifetime>,
}

/// How the instances of a class are freed (`docs/spec/objects.md` 2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// On their own, when nothing refers to them (`TRefObject` and its descendants).
    ReferenceCounted,
    /// With `Free`.
    Manual,
}

impl Decl {
    /// Whether other units do not see it (`private`, `strict private`).
    pub fn is_private(&self) -> bool {
        matches!(self.visibility, Some("private" | "strict private"))
    }

    pub fn has_name(&self, name: &str) -> bool {
        self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    /// Whether it only announces a type (`TFoo = class;`).
    pub fn is_forward(&self) -> bool {
        let definition = self
            .type_info
            .as_ref()
            .and_then(|i| i.definition.as_deref());
        definition
            .is_some_and(|t| t.eq_ignore_ascii_case("class") || t.eq_ignore_ascii_case("interface"))
    }
}

/// Reads units, keeping their files and the errors found.
pub struct Reader {
    build: BuildConfig,
    pub sources: SourceMap,
    pub errors: Vec<Diagnostic>,
    /// The files that could not be read or have errors, as shown.
    pub failed: Vec<String>,
}

impl Reader {
    /// `defines`: the symbols of `--define`.
    pub fn new(defines: Vec<String>) -> Reader {
        Reader {
            build: BuildConfig {
                defines,
                ..Default::default()
            },
            sources: SourceMap::new(),
            errors: Vec::new(),
            failed: Vec::new(),
        }
    }

    /// Reads the unit in the file `path` (`bytes`). `{$I}` reads through `provider`, only under
    /// `include_root`. `None` when the file has errors, which are added to
    /// [`Reader::errors`], or is not a unit.
    pub fn read(
        &mut self,
        path: &str,
        bytes: Vec<u8>,
        include_root: Option<String>,
        provider: &mut dyn SourceProvider,
    ) -> Option<Unit> {
        let build = BuildConfig {
            include_root,
            ..self.build.clone()
        };
        let file = self.sources.add(SourceFile::new(path, bytes));
        let mut sink = DiagnosticSink::new();
        let Front { root, .. } = front(file, &mut self.sources, provider, &build, &mut sink);
        let errors: Vec<Diagnostic> = sink
            .into_vec()
            .into_iter()
            .filter(Diagnostic::is_error)
            .collect();
        if !errors.is_empty() {
            self.errors.extend(errors);
            self.failed.push(path.to_string());
            return None;
        }
        unit_of(file, &root, &self.sources)
    }
}

/// The declarations of the unit in the tree `root` of `file`. `None` for another kind of file.
pub(crate) fn unit_of(file: FileId, root: &SyntaxNode, sources: &SourceMap) -> Option<Unit> {
    let unit = ast::SourceFile::cast(root.clone())?.unit()?;
    Some(Builder { file, sources }.unit(&unit))
}

struct Builder<'a> {
    file: FileId,
    sources: &'a SourceMap,
}

impl Builder<'_> {
    fn unit(&self, unit: &ast::Unit) -> Unit {
        let mut out = Unit {
            name: unit
                .header()
                .and_then(|h| h.name())
                .map(|n| n.text())
                .unwrap_or_default(),
            doc: unit
                .syntax()
                .first_token()
                .and_then(|t| self.doc_before(&t)),
            ..Default::default()
        };
        if let Some(interface) = unit.interface() {
            for item in interface.items() {
                if let ast::Item::Uses(uses) = item {
                    out.uses.extend(uses.items().filter_map(|i| {
                        Some(Use {
                            name: i.name()?.text(),
                            alias: i.alias().map(|a| a.name().to_string()),
                        })
                    }));
                }
            }
            out.decls = self.decls(interface.syntax(), None);
        }
        out
    }

    /// The declarations among the children of `parent`, in source order. `visibility` is that of
    /// the first members of a type (`None` outside a class, record or helper).
    fn decls(&self, parent: &SyntaxNode, mut visibility: Option<&'static str>) -> Vec<Decl> {
        let mut out = Vec::new();
        for node in parent.children() {
            let first = out.len();
            match node.kind() {
                VISIBILITY => {
                    if visibility.is_some() {
                        visibility = Some(visibility_name(&flat(&node)));
                    }
                }
                CONST_SECTION
                | RESOURCESTRING_SECTION
                | VAR_SECTION
                | CLASS_VAR_SECTION
                | TYPE_SECTION => self.section(&node, &mut out),
                ROUTINE_DECL | ROUTINE_HEADER_DECL | METHOD_DECL => out.push(self.routine(&node)),
                PROPERTY_DECL => out.push(self.property(&node)),
                FIELD_DECL => out.push(self.variable(&node, Kind::Field, "")),
                _ => {}
            }
            for d in &mut out[first..] {
                d.visibility = visibility;
            }
        }
        drop_forward_types(&mut out);
        out
    }

    /// The declarations of a `const`, `resourcestring`, `var`, `class var` or `type` section.
    fn section(&self, section: &SyntaxNode, out: &mut Vec<Decl>) {
        let keyword = flat_elements(
            section
                .children_with_tokens()
                .take_while(|e| e.as_token().is_some()),
        );
        let first = out.len();
        for node in section.children() {
            out.push(match node.kind() {
                TYPE_DECL => self.type_decl(&node, &keyword),
                VAR_DECL => self.variable(&node, Kind::Var, &keyword),
                // `var` and `class var` of a type
                FIELD_DECL => self.variable(&node, Kind::Field, &keyword),
                CONST_DECL if section.kind() == RESOURCESTRING_SECTION => {
                    self.variable(&node, Kind::ResourceString, &keyword)
                }
                CONST_DECL => self.variable(&node, Kind::Const, &keyword),
                _ => continue,
            });
        }
        // `/// ...` before `const Max = 10;`: the declaration starts on the line of the keyword
        if let Some(d) = out.get_mut(first)
            && d.doc.is_none()
            && let Some(keyword) = section.first_token()
            && self.place(keyword.text_range()) == d.place
        {
            d.doc = self.doc_before(&keyword);
        }
    }

    /// A constant, variable or field; `keyword` is that of its section.
    fn variable(&self, node: &SyntaxNode, kind: Kind, keyword: &str) -> Decl {
        let mut d = self.decl(node, kind, names_of(node));
        d.of_class = keyword.to_ascii_lowercase().starts_with("class");
        if !keyword.is_empty() {
            d.text = format!("{keyword} {}", d.text);
        }
        d.ty = type_of(node);
        d.value = value_of(node);
        d
    }

    fn property(&self, node: &SyntaxNode) -> Decl {
        let mut d = self.decl(node, Kind::Property, names_of(node));
        d.of_class = has_token(node, CLASS_KW);
        if let Some(params) = node.children().find(|n| n.kind() == PROPERTY_PARAMS) {
            d.params = params_of(&params);
        }
        d.ty = return_type(node);
        let has = |kind| {
            node.children()
                .any(|n| n.kind() == PROPERTY_SPEC && has_token(&n, kind))
        };
        d.accessors = Some((has(READ_KW), has(WRITE_KW)));
        d
    }

    fn routine(&self, node: &SyntaxNode) -> Decl {
        let header = node.children().find(|n| n.kind() == ROUTINE_HEADER);
        let header = header.as_ref().unwrap_or(node);
        let has = |kind| has_token(header, kind);
        let kind = if has(CONSTRUCTOR_KW) {
            Kind::Constructor
        } else if has(DESTRUCTOR_KW) {
            Kind::Destructor
        } else if has(OPERATOR_KW) {
            Kind::Operator
        } else if has(FUNCTION_KW) {
            Kind::Function
        } else {
            Kind::Procedure
        };
        let name = header
            .children()
            .find_map(ast::QualifiedName::cast)
            .map(|n| n.text())
            .or_else(|| names_of(header).pop());
        let mut d = self.decl(node, kind, name.into_iter().collect());
        d.of_class = has(CLASS_KW) && kind != Kind::Operator;
        if let Some(params) = header.children().find(|n| n.kind() == PARAM_LIST) {
            d.params = params_of(&params);
        }
        d.other_params = header
            .descendants()
            .filter_map(ast::TypeParams::cast)
            .flat_map(|p| type_param_names(&p))
            .collect();
        d.ty = return_type(header);
        d.directives = node
            .children()
            .filter(|n| matches!(n.kind(), ROUTINE_DIRECTIVE | METHOD_DIRECTIVE))
            .map(|n| flat(&n))
            .collect();
        d
    }

    fn type_decl(&self, node: &SyntaxNode, keyword: &str) -> Decl {
        let mut d = self.decl(node, Kind::Type, names_of(node));
        let mut info = TypeInfo {
            form: "alias",
            ..Default::default()
        };
        let params = node.children().find_map(ast::TypeParams::cast);
        info.params = params.iter().flat_map(type_param_names).collect();
        let spec = node.children().find_map(ast::TypeSpec::cast);
        if let Some(spec) = &spec {
            info.form = type_form(spec);
            let node = spec.syntax();
            let parents = node.children().find(|n| n.kind() == CLASS_PARENTS);
            // The parent of an interface is in no node of its own
            let parents = parents
                .as_ref()
                .or((node.kind() == INTERFACE_TYPE).then_some(node));
            info.parents = parents
                .iter()
                .flat_map(|p| p.children())
                .filter_map(ast::TypeSpec::cast)
                .map(|t| flat(t.syntax()))
                .collect();
            if matches!(spec, ast::TypeSpec::Proc(_) | ast::TypeSpec::Reference(_))
                && let Some(list) = node.descendants().find(|n| n.kind() == PARAM_LIST)
            {
                d.other_params = params_of(&list).into_iter().map(|p| p.name).collect();
            }
            if let ast::TypeSpec::Helper(h) = spec {
                info.helper_for = h.target().map(|t| flat(t.syntax()));
            }
            match spec {
                ast::TypeSpec::Enum(e) => {
                    d.members = e.values().map(|v| self.enum_value(v.syntax())).collect();
                }
                _ if has_token(node, END_KW) => {
                    self.members(node, spec, &mut d);
                }
                _ => {}
            }
            if d.end.is_none() {
                info.definition = Some(flat(node));
            }
        }
        d.text = format!("{keyword} {}", d.text);
        d.type_info = Some(info);
        d
    }

    /// The members of the type `spec` (`node`), which ends with `end`, and its text around them.
    fn members(&self, node: &SyntaxNode, spec: &ast::TypeSpec, d: &mut Decl) {
        let body = node
            .children()
            .find(|n| matches!(n.kind(), CLASS_BODY | INTERFACE_BODY));
        let visibility = match spec {
            ast::TypeSpec::Interface(_) => None,
            _ => Some("public"),
        };
        d.members = self.decls(body.as_ref().unwrap_or(node), visibility);
        // The heading ends before the first member, or before the final `end`
        let end = node
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .filter(|t| t.kind() == END_KW)
            .last()
            .expect("checked by the caller");
        let first = match &body {
            Some(b) => b.text_range().start(),
            None => node
                .children()
                .find(|n| {
                    !matches!(
                        n.kind(),
                        CLASS_PARENTS | GUID_SPEC | TYPE_REF | GENERIC_TYPE_REF | NESTED_TYPE_REF
                    )
                })
                .map_or(end.text_range().start(), |n| n.text_range().start()),
        };
        let decl = node.parent().expect("a type in a declaration");
        let tokens = || {
            decl.descendants_with_tokens()
                .filter_map(|e| e.into_token())
        };
        d.text = join(tokens().take_while(|t| t.text_range().start() < first));
        d.end =
            Some(join(tokens().skip_while(|t| {
                t.text_range().start() < end.text_range().start()
            })));
    }

    fn enum_value(&self, node: &SyntaxNode) -> Decl {
        let mut d = self.decl(node, Kind::EnumValue, names_of(node));
        d.value = value_of(node);
        d
    }

    fn decl(&self, node: &SyntaxNode, kind: Kind, names: Vec<String>) -> Decl {
        let attributes = node
            .children()
            .filter(|n| n.kind() == ATTRIBUTE_LIST)
            .flat_map(|l| l.children().filter(|n| n.kind() == ATTRIBUTE))
            .map(|a| attribute(&a))
            .collect();
        Decl {
            kind,
            names,
            visibility: None,
            of_class: false,
            attributes,
            doc: self.doc_of(node),
            forward_doc: None,
            name_range: name_range(node),
            text: flat(node),
            end: None,
            members: Vec::new(),
            params: Vec::new(),
            other_params: Vec::new(),
            ty: None,
            value: None,
            directives: Vec::new(),
            accessors: None,
            type_info: None,
            place: self.place(node.text_range()),
        }
    }

    /// The comment of the declaration `node`: the one before it, then the one between its
    /// attributes and the rest.
    fn doc_of(&self, node: &SyntaxNode) -> Option<Comment> {
        let mut doc = node.first_token().and_then(|t| self.doc_before(&t));
        let attributes = node
            .children()
            .filter(|n| n.kind() == ATTRIBUTE_LIST)
            .last();
        let inner = attributes
            .and_then(|a| next_significant(a.last_token()?))
            .and_then(|t| self.doc_before(&t));
        match (&mut doc, inner) {
            (Some(d), Some(inner)) => d.lines.extend(inner.lines),
            (None, inner) => doc = inner,
            _ => {}
        }
        doc
    }

    /// The `///` lines right above the line of `token`, which must start its line.
    fn doc_before(&self, token: &SyntaxToken) -> Option<Comment> {
        let mut lines = Vec::new();
        let mut at = previous_on_line(token);
        while let Some(newline) = at.filter(|t| t.kind() == NEWLINE) {
            let Some(comment) = previous_on_line(&newline).filter(|t| t.kind() == DOC_COMMENT)
            else {
                break;
            };
            // A comment after code on its line is not that of the next declaration
            let before = previous_on_line(&comment);
            if before
                .as_ref()
                .is_some_and(|t| !matches!(t.kind(), NEWLINE | BOM))
            {
                break;
            }
            let text = comment.text();
            let text = text.strip_prefix("///").unwrap_or(text);
            lines.push(CommentLine {
                text: text.strip_prefix(' ').unwrap_or(text).to_string(),
                range: comment.text_range(),
                place: self.place(comment.text_range()),
            });
            at = before;
        }
        lines.reverse();
        (!lines.is_empty()).then_some(Comment { lines })
    }

    /// The line where `range` starts, in the file it was read from (`{$I}`).
    fn place(&self, range: TextRange) -> Place {
        let span = self.sources.resolve(Span::new(self.file, range));
        Place {
            file: span.file,
            line: self.sources.line_col(span).line,
        }
    }
}

/// Leaves out the forward declarations (`TFoo = class;`) of the types declared in full after
/// them, which keep the comments of those.
fn drop_forward_types(decls: &mut Vec<Decl>) {
    let key = |d: &Decl| {
        let params = d.type_info.as_ref().map_or(0, |i| i.params.len());
        (d.names.first().map(|n| n.to_ascii_lowercase()), params)
    };
    let full: Vec<_> = decls
        .iter()
        .filter(|d| d.kind == Kind::Type && !d.is_forward())
        .map(key)
        .collect();
    let mut comments = Vec::new();
    decls.retain_mut(|d| {
        let keep = !d.is_forward() || !full.contains(&key(d));
        if !keep && let Some(doc) = d.doc.take() {
            comments.push((key(d), doc));
        }
        keep
    });
    for (of, doc) in comments {
        if let Some(d) = decls
            .iter_mut()
            .find(|d| d.kind == Kind::Type && key(d) == of)
        {
            d.forward_doc = Some(doc);
        }
    }
}

fn visibility_name(text: &str) -> &'static str {
    match text.to_ascii_lowercase().as_str() {
        "strict private" => "strict private",
        "private" => "private",
        "strict protected" => "strict protected",
        "protected" => "protected",
        "published" => "published",
        _ => "public",
    }
}

fn type_form(spec: &ast::TypeSpec) -> &'static str {
    match spec {
        ast::TypeSpec::Ref(_) | ast::TypeSpec::Generic(_) | ast::TypeSpec::Nested(_) => "alias",
        ast::TypeSpec::Record(_) => "record",
        ast::TypeSpec::Array(_) => "array",
        ast::TypeSpec::Class(_) => "class",
        ast::TypeSpec::ClassRef(_) => "class_reference",
        ast::TypeSpec::Interface(_) => "interface",
        ast::TypeSpec::Enum(_) => "enum",
        ast::TypeSpec::Subrange(_) => "subrange",
        ast::TypeSpec::Set(_) => "set",
        ast::TypeSpec::Proc(_) => "procedural",
        ast::TypeSpec::Reference(_) => "reference",
        ast::TypeSpec::Helper(_) => "helper",
        ast::TypeSpec::Distinct(_) => "distinct",
    }
}

fn attribute(node: &SyntaxNode) -> Attribute {
    Attribute {
        name: node
            .children()
            .find_map(ast::QualifiedName::cast)
            .map(|n| n.text())
            .unwrap_or_default(),
        args: node
            .children()
            .filter(|n| n.kind() == ARG_LIST)
            .flat_map(|l| l.children())
            .map(|a| flat(&a))
            .collect(),
    }
}

fn params_of(list: &SyntaxNode) -> Vec<Param> {
    let mut out = Vec::new();
    for group in list.children().filter_map(ast::ParamGroup::cast) {
        let mode = match group.mode() {
            ast::ParamMode::Value => None,
            ast::ParamMode::Const => Some("const"),
            ast::ParamMode::Var => Some("var"),
            ast::ParamMode::Out => Some("out"),
        };
        for name in group.names() {
            out.push(Param {
                name: name.name().to_string(),
                mode,
                ty: group.type_ref().map(|t| flat(t.syntax())),
                default: group.default_value().map(|v| flat(v.syntax())),
            });
        }
    }
    out
}

fn return_type(node: &SyntaxNode) -> Option<String> {
    node.children()
        .find(|n| n.kind() == RETURN_TYPE)
        .map(|n| flat(&n))
}

fn type_of(node: &SyntaxNode) -> Option<String> {
    node.children()
        .find_map(ast::TypeSpec::cast)
        .map(|t| flat(t.syntax()))
}

/// What is after the `=` of a constant, a variable or a value of an enumeration.
fn value_of(node: &SyntaxNode) -> Option<String> {
    node.children_with_tokens()
        .skip_while(|e| e.kind() != EQ)
        .find_map(|e| e.into_node())
        .map(|n| flat(&n))
}

/// The names a declaration starts with: those of its list, or its identifier.
fn names_of(node: &SyntaxNode) -> Vec<String> {
    if let Some(list) = node.children().find_map(ast::IdentList::cast) {
        return list.idents().map(|t| t.name().to_string()).collect();
    }
    node.children_with_tokens()
        .filter_map(|e| e.into_token())
        .find(|t| t.kind() == IDENT)
        .map(|t| t.name().to_string())
        .into_iter()
        .collect()
}

/// Where the first name of a declaration is.
fn name_range(node: &SyntaxNode) -> TextRange {
    node.descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .find(|t| {
            t.kind() == IDENT
                && t.parent_ancestors()
                    .take_while(|n| n != node)
                    .all(|n| n.kind() != ATTRIBUTE_LIST)
        })
        .map_or(node.text_range(), |t| t.text_range())
}

fn type_param_names(params: &ast::TypeParams) -> Vec<String> {
    params
        .groups()
        .flat_map(|g| g.names())
        .map(|t| t.name().to_string())
        .collect()
}

fn has_token(node: &SyntaxNode, kind: SyntaxKind) -> bool {
    node.children_with_tokens().any(|e| e.kind() == kind)
}

/// The token before `token`, over the blanks of its line.
fn previous_on_line(token: &SyntaxToken) -> Option<SyntaxToken> {
    let mut t = token.prev_token()?;
    while t.kind() == WHITESPACE {
        t = t.prev_token()?;
    }
    Some(t)
}

fn next_significant(token: SyntaxToken) -> Option<SyntaxToken> {
    let mut t = token.next_token()?;
    while t.kind().is_trivia() {
        t = t.next_token()?;
    }
    Some(t)
}

/// The text of a node on one line, without its comments and directives.
fn flat(node: &SyntaxNode) -> String {
    join(
        node.descendants_with_tokens()
            .filter_map(|e| e.into_token()),
    )
}

fn flat_elements(elements: impl Iterator<Item = SyntaxElement>) -> String {
    join(elements.flat_map(|e| {
        match e {
            SyntaxElement::Token(t) => vec![t],
            SyntaxElement::Node(n) => n
                .descendants_with_tokens()
                .filter_map(|e| e.into_token())
                .collect(),
        }
    }))
}

/// The tokens on one line: one space where there was trivia between two of them, except inside
/// brackets and before `,` and `;`.
fn join(tokens: impl Iterator<Item = SyntaxToken>) -> String {
    let mut out = String::new();
    let mut space = false;
    for t in tokens {
        if t.kind().is_trivia() {
            space = true;
            continue;
        }
        if space
            && !out.is_empty()
            && !out.ends_with(['(', '['])
            && !matches!(t.kind(), R_PAREN | R_BRACK | COMMA | SEMICOLON)
        {
            out.push(' ');
        }
        space = false;
        out.push_str(t.text());
    }
    out
}
