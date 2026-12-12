//! The extension crate of the calculator (`docs/spec/build.md` 6.1): the unit `Calc.Expr`, which
//! parses and evaluates arithmetic expressions such as `(price - discount) * 1.1`.

/// Arithmetic expressions: numbers, variables, `+ - * /`, unary `-` and parentheses.
#[puy_ext::pascal_module(unit = "Calc.Expr")]
pub mod expr {
    use puy_ext::prelude::*;

    /// A malformed expression, a division by zero, or a variable without a value.
    #[pascal_exception(name = "ECalcError")]
    pub struct CalcError;

    /// Returns the value of the variable `Name`.
    #[pascal_callback(name = "TVariableLookup")]
    pub type VariableLookup = fn(name: String) -> f64;

    /// The value of `Source`, an expression without variables. Raises `ECalcError` if it is
    /// malformed or has a variable.
    #[pascal_function]
    pub fn evaluate(source: &str) -> Result<f64, PasError> {
        let node = parse(source)?;
        if let Some(name) = node.variables().first() {
            return Err(CalcError::error(format!(
                "`{name}` is a variable: use TExpression to give it a value"
            )));
        }
        node.eval(&[])
    }

    /// An expression parsed once and evaluated with different values of its variables.
    #[pascal_class(name = "TExpression")]
    pub struct Expression {
        source: String,
        node: Node,
        variables: Vec<String>,
    }

    #[pascal_methods]
    impl Expression {
        /// Parses `Source`. Raises `ECalcError` if it is malformed.
        #[pascal_constructor]
        pub fn new(source: &str) -> Result<Self, PasError> {
            let node = parse(source)?;
            let variables = node.variables();
            Ok(Expression {
                source: source.to_string(),
                node,
                variables,
            })
        }

        /// The text the expression was parsed from.
        #[pascal_function(getter = "Source")]
        pub fn get_source(&self) -> String {
            self.source.clone()
        }

        /// The names of the variables, in the order they first appear.
        pub fn variables(&self) -> Vec<String> {
            self.variables.clone()
        }

        /// The value of the expression: calls `Lookup` once for each variable. An exception
        /// raised in `Lookup` reaches the caller as it is.
        pub fn evaluate(
            &self,
            ctx: &mut CallCtx<'_>,
            lookup: PasFn<VariableLookup>,
        ) -> Result<f64, PasError> {
            let mut values = Vec::with_capacity(self.variables.len());
            for name in &self.variables {
                let value = ctx.call(&lookup, vec![Value::from(name.as_str())])?;
                let value = value
                    .as_float()
                    .ok_or_else(|| PasError::invalid_operation("the lookup returned no real"))?;
                values.push((name.as_str(), value));
            }
            self.node.eval(&values)
        }
    }

    /// A parsed expression.
    enum Node {
        Number(f64),
        Variable(String),
        Negate(Box<Node>),
        Binary(char, Box<Node>, Box<Node>),
    }

    impl Node {
        /// The names of the variables, in the order they first appear, each once.
        fn variables(&self) -> Vec<String> {
            fn walk(node: &Node, out: &mut Vec<String>) {
                match node {
                    Node::Number(_) => {}
                    Node::Variable(name) => {
                        if !out.contains(name) {
                            out.push(name.clone());
                        }
                    }
                    Node::Negate(inner) => walk(inner, out),
                    Node::Binary(_, left, right) => {
                        walk(left, out);
                        walk(right, out);
                    }
                }
            }
            let mut out = Vec::new();
            walk(self, &mut out);
            out
        }

        /// The value of the node, with the values of its variables from `values`.
        fn eval(&self, values: &[(&str, f64)]) -> Result<f64, PasError> {
            match self {
                Node::Number(v) => Ok(*v),
                Node::Variable(name) => values
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|&(_, v)| v)
                    .ok_or_else(|| CalcError::error(format!("no value for `{name}`"))),
                Node::Negate(inner) => Ok(-inner.eval(values)?),
                Node::Binary(op, left, right) => {
                    let (a, b) = (left.eval(values)?, right.eval(values)?);
                    match op {
                        '+' => Ok(a + b),
                        '-' => Ok(a - b),
                        '*' => Ok(a * b),
                        _ if b == 0.0 => Err(CalcError::error("division by zero")),
                        _ => Ok(a / b),
                    }
                }
            }
        }
    }

    /// A token of an expression (the tokenizer keeps its column, 1-based in characters, next to
    /// it).
    #[derive(Clone, PartialEq)]
    enum Token {
        Number(f64),
        Name(String),
        Symbol(char),
        End,
    }

    impl Token {
        /// The token as an error message names it.
        fn describe(&self) -> String {
            match self {
                Token::Number(v) => format!("`{v}`"),
                Token::Name(name) => format!("`{name}`"),
                Token::Symbol(c) => format!("`{c}`"),
                Token::End => "the end".to_string(),
            }
        }
    }

    /// Splits `source` into tokens, each with its column; the last is `Token::End`.
    fn tokenize(source: &str) -> Result<Vec<(Token, usize)>, PasError> {
        let chars: Vec<char> = source.chars().collect();
        let mut tokens = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let column = i + 1;
            if c.is_whitespace() {
                i += 1;
            } else if c.is_ascii_digit() {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < chars.len() && chars[i] == '.' {
                    i += 1;
                    if !(i < chars.len() && chars[i].is_ascii_digit()) {
                        return Err(CalcError::error(format!(
                            "expected a digit after `.` at column {}",
                            i + 1
                        )));
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let text: String = chars[start..i].iter().collect();
                let value = text.parse().expect("digits with at most one point parse");
                tokens.push((Token::Number(value), column));
            } else if c.is_ascii_alphabetic() || c == '_' {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                tokens.push((Token::Name(chars[start..i].iter().collect()), column));
            } else if "+-*/()".contains(c) {
                tokens.push((Token::Symbol(c), column));
                i += 1;
            } else {
                return Err(CalcError::error(format!(
                    "unexpected `{c}` at column {column}"
                )));
            }
        }
        tokens.push((Token::End, chars.len() + 1));
        Ok(tokens)
    }

    /// The deepest an expression may nest: its tree, and the parentheses and unary minuses the
    /// parser descends through. The parser, `Node::eval` and `Node::variables` recurse on the
    /// Rust stack, so a deeper expression is an `ECalcError` instead of a stack overflow.
    const MAX_DEPTH: usize = 256;

    /// Parses `source` (recursive descent; `*` and `/` bind tighter than `+` and `-`, all
    /// left-associative).
    fn parse(source: &str) -> Result<Node, PasError> {
        let mut parser = Parser {
            tokens: tokenize(source)?,
            pos: 0,
            nesting: 0,
        };
        let (node, _) = parser.sum()?;
        parser.expect(&Token::End, "an operator")?;
        Ok(node)
    }

    /// A parsed node and the depth of its tree.
    type Parsed = (Node, usize);

    struct Parser {
        tokens: Vec<(Token, usize)>,
        pos: usize,
        /// The parentheses and unary minuses being parsed.
        nesting: usize,
    }

    impl Parser {
        fn peek(&self) -> &Token {
            &self.tokens[self.pos].0
        }

        /// Takes the next token if it is the symbol `c`.
        fn eat(&mut self, c: char) -> bool {
            if *self.peek() == Token::Symbol(c) {
                self.pos += 1;
                true
            } else {
                false
            }
        }

        /// The error for the next token, where `expected` was expected.
        fn unexpected(&self, expected: &str) -> PasError {
            let (token, column) = &self.tokens[self.pos];
            CalcError::error(format!(
                "unexpected {} at column {column}, expected {expected}",
                token.describe()
            ))
        }

        fn expect(&mut self, token: &Token, expected: &str) -> Result<(), PasError> {
            if self.peek() == token {
                self.pos += 1;
                Ok(())
            } else {
                Err(self.unexpected(expected))
            }
        }

        /// The error if `depth` is past [`MAX_DEPTH`]; the column is that of the token before
        /// the next one.
        fn check_depth(&self, depth: usize) -> Result<(), PasError> {
            if depth <= MAX_DEPTH {
                return Ok(());
            }
            let column = self.tokens[self.pos.saturating_sub(1)].1;
            Err(CalcError::error(format!(
                "the expression nests more than {MAX_DEPTH} deep at column {column}"
            )))
        }

        /// The binary node of `op`, checking its depth.
        fn binary(&self, op: char, left: Parsed, right: Parsed) -> Result<Parsed, PasError> {
            let depth = left.1.max(right.1) + 1;
            self.check_depth(depth)?;
            Ok((Node::Binary(op, Box::new(left.0), Box::new(right.0)), depth))
        }

        /// sum = product { ("+" | "-") product }
        fn sum(&mut self) -> Result<Parsed, PasError> {
            let mut parsed = self.product()?;
            loop {
                let op = if self.eat('+') {
                    '+'
                } else if self.eat('-') {
                    '-'
                } else {
                    return Ok(parsed);
                };
                let right = self.product()?;
                parsed = self.binary(op, parsed, right)?;
            }
        }

        /// product = unary { ("*" | "/") unary }
        fn product(&mut self) -> Result<Parsed, PasError> {
            let mut parsed = self.unary()?;
            loop {
                let op = if self.eat('*') {
                    '*'
                } else if self.eat('/') {
                    '/'
                } else {
                    return Ok(parsed);
                };
                let right = self.unary()?;
                parsed = self.binary(op, parsed, right)?;
            }
        }

        /// unary = "-" unary | number | name | "(" sum ")"
        fn unary(&mut self) -> Result<Parsed, PasError> {
            if self.eat('-') {
                self.nested(|p| {
                    let (node, depth) = p.unary()?;
                    p.check_depth(depth + 1)?;
                    Ok((Node::Negate(Box::new(node)), depth + 1))
                })
            } else {
                match self.peek().clone() {
                    Token::Number(v) => {
                        self.pos += 1;
                        Ok((Node::Number(v), 0))
                    }
                    Token::Name(name) => {
                        self.pos += 1;
                        Ok((Node::Variable(name), 0))
                    }
                    Token::Symbol('(') => {
                        self.pos += 1;
                        let parsed = self.nested(Parser::sum)?;
                        self.expect(&Token::Symbol(')'), "`)`")?;
                        Ok(parsed)
                    }
                    _ => Err(self.unexpected("a number, a name or `(`")),
                }
            }
        }

        /// Runs `parse` one level of nesting deeper, after the token just taken.
        fn nested(
            &mut self,
            parse: impl FnOnce(&mut Parser) -> Result<Parsed, PasError>,
        ) -> Result<Parsed, PasError> {
            self.nesting += 1;
            self.check_depth(self.nesting)?;
            let parsed = parse(self);
            self.nesting -= 1;
            parsed
        }
    }
}

/// The extensions of this crate.
pub fn extensions() -> Vec<&'static puy_ext::Extension> {
    vec![expr::extension()]
}
