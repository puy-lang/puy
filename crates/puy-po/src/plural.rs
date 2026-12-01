use std::sync::LazyLock;

use crate::PoErrorKind;

const MAX_EXPRESSION_CHARS: usize = 256;
const MAX_NESTING: usize = 32;

pub(crate) static DEFAULT_RULE: LazyLock<Rule> =
    LazyLock::new(|| Rule::parse(2, "(n != 1)").expect("the built-in plural expression is valid"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    pub count: usize,
    pub expression: String,
    tree: Vec<Node>,
    root: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Number(i64),
    Count,
    Not(usize),
    Negate(usize),
    Binary(Binary, usize, usize),
    Conditional(usize, usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binary {
    Multiply,
    Divide,
    Remainder,
    Add,
    Subtract,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    And,
    Or,
}

impl Binary {
    fn calculate(self, left: i64, right: i64) -> Option<i64> {
        Some(match self {
            Self::Multiply => left.wrapping_mul(right),
            Self::Divide if right != 0 => left.wrapping_div(right),
            Self::Remainder if right != 0 => left.wrapping_rem(right),
            Self::Divide | Self::Remainder => return None,
            Self::Add => left.wrapping_add(right),
            Self::Subtract => left.wrapping_sub(right),
            Self::Less => i64::from(left < right),
            Self::LessEqual => i64::from(left <= right),
            Self::Greater => i64::from(left > right),
            Self::GreaterEqual => i64::from(left >= right),
            Self::Equal => i64::from(left == right),
            Self::NotEqual => i64::from(left != right),
            Self::And | Self::Or => i64::from(right != 0),
        })
    }

    fn short_circuit(self, left: i64) -> Option<i64> {
        match self {
            Self::And if left == 0 => Some(0),
            Self::Or if left != 0 => Some(1),
            _ => None,
        }
    }
}

enum Frame {
    Visit(usize),
    Not,
    Negate,
    Left(Binary, usize),
    Right(Binary, i64),
    Select(usize, usize),
}

impl Rule {
    pub fn parse(count: usize, expression: &str) -> Result<Self, (PoErrorKind, usize)> {
        if let Some((at, _)) = expression.char_indices().nth(MAX_EXPRESSION_CHARS) {
            return Err((PoErrorKind::PluralExpressionTooLong, at));
        }
        let mut parser = Parser {
            input: expression,
            offset: 0,
            tree: Vec::new(),
        };
        let root = parser.expression(0, 0)?;
        if !parser.remaining().is_empty() {
            return Err(parser.invalid());
        }
        Ok(Self {
            count,
            expression: expression.to_owned(),
            tree: parser.tree,
            root,
        })
    }

    pub fn index(&self, n: i64) -> usize {
        self.evaluate(n)
            .and_then(|value| usize::try_from(value).ok())
            .filter(|&index| index < self.count)
            .unwrap_or(0)
    }

    fn evaluate(&self, n: i64) -> Option<i64> {
        let mut stack = vec![Frame::Visit(self.root)];
        let mut value = 0;
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Visit(index) => match self.tree[index] {
                    Node::Number(number) => value = number,
                    Node::Count => value = n,
                    Node::Not(child) => {
                        stack.push(Frame::Not);
                        stack.push(Frame::Visit(child));
                    }
                    Node::Negate(child) => {
                        stack.push(Frame::Negate);
                        stack.push(Frame::Visit(child));
                    }
                    Node::Binary(op, left, right) => {
                        stack.push(Frame::Left(op, right));
                        stack.push(Frame::Visit(left));
                    }
                    Node::Conditional(condition, yes, no) => {
                        stack.push(Frame::Select(yes, no));
                        stack.push(Frame::Visit(condition));
                    }
                },
                Frame::Not => value = i64::from(value == 0),
                Frame::Negate => value = value.wrapping_neg(),
                Frame::Left(op, right) => {
                    if let Some(result) = op.short_circuit(value) {
                        value = result;
                    } else {
                        stack.push(Frame::Right(op, value));
                        stack.push(Frame::Visit(right));
                    }
                }
                Frame::Right(op, left) => value = op.calculate(left, value)?,
                Frame::Select(yes, no) => {
                    stack.push(Frame::Visit(if value != 0 { yes } else { no }));
                }
            }
        }
        Some(value)
    }
}

struct Parser<'a> {
    input: &'a str,
    offset: usize,
    tree: Vec<Node>,
}

impl Parser<'_> {
    fn expression(&mut self, minimum: u8, depth: usize) -> Result<usize, (PoErrorKind, usize)> {
        let mut left = self.prefix(depth)?;
        while let Some((symbol, op, precedence)) = self.binary() {
            if precedence < minimum {
                break;
            }
            self.offset += symbol.len();
            let right = self.expression(precedence + 1, depth)?;
            left = self.push(Node::Binary(op, left, right));
        }
        // Ternary is below all binary operators and associates to the right.
        if minimum == 0 && self.consume("?") {
            let nested = self.nest(depth)?;
            let yes = self.expression(0, nested)?;
            if !self.consume(":") {
                return Err(self.invalid());
            }
            let no = self.expression(0, nested)?;
            left = self.push(Node::Conditional(left, yes, no));
        }
        Ok(left)
    }

    fn prefix(&mut self, depth: usize) -> Result<usize, (PoErrorKind, usize)> {
        if self.consume("(") {
            let value = self.expression(0, self.nest(depth)?)?;
            return if self.consume(")") {
                Ok(value)
            } else {
                Err(self.invalid())
            };
        }
        if self.consume("!") {
            let child = self.prefix(self.nest(depth)?)?;
            return Ok(self.push(Node::Not(child)));
        }
        if self.consume("-") {
            let child = self.prefix(self.nest(depth)?)?;
            return Ok(self.push(Node::Negate(child)));
        }
        if self.consume("n") {
            return Ok(self.push(Node::Count));
        }

        let mut digits = 0;
        let mut value = 0i64;
        for digit in self.remaining().bytes().take_while(u8::is_ascii_digit) {
            value = value.wrapping_mul(10).wrapping_add(i64::from(digit - b'0'));
            digits += 1;
        }
        if digits == 0 {
            return Err(self.invalid());
        }
        self.offset += digits;
        Ok(self.push(Node::Number(value)))
    }

    fn binary(&mut self) -> Option<(&'static str, Binary, u8)> {
        use Binary::*;
        const OPS: [(&str, Binary, u8); 13] = [
            ("||", Or, 1),
            ("&&", And, 2),
            ("==", Equal, 3),
            ("!=", NotEqual, 3),
            ("<=", LessEqual, 4),
            (">=", GreaterEqual, 4),
            ("<", Less, 4),
            (">", Greater, 4),
            ("+", Add, 5),
            ("-", Subtract, 5),
            ("*", Multiply, 6),
            ("/", Divide, 6),
            ("%", Remainder, 6),
        ];
        let remaining = self.remaining();
        OPS.into_iter()
            .find(|(symbol, _, _)| remaining.starts_with(symbol))
    }

    fn push(&mut self, node: Node) -> usize {
        let index = self.tree.len();
        self.tree.push(node);
        index
    }

    fn remaining(&mut self) -> &'_ str {
        let input = &self.input[self.offset..];
        let trimmed = input.trim_ascii_start();
        self.offset += input.len() - trimmed.len();
        trimmed
    }

    fn consume(&mut self, token: &str) -> bool {
        if !self.remaining().starts_with(token) {
            return false;
        }
        self.offset += token.len();
        true
    }

    fn nest(&self, depth: usize) -> Result<usize, (PoErrorKind, usize)> {
        if depth == MAX_NESTING {
            return Err((PoErrorKind::PluralExpressionTooDeep, self.offset - 1));
        }
        Ok(depth + 1)
    }

    fn invalid(&self) -> (PoErrorKind, usize) {
        (PoErrorKind::InvalidPluralExpression, self.offset)
    }
}
