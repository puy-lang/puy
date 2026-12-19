// The coloring of the Playground's source (docs/spec/playground.md 6.1): splits a source into
// the tokens of docs/spec/lexical.md and gives the reserved words, the strings, the comments, the
// numbers and the directives a class each. The HTML, JavaScript and CSS files are split by
// tokenizeHtml, tokenizeJs and tokenizeCss into the same kinds. The page lays the colored text
// under its field and splits the whole source again on every change, making again only the lines
// that changed.
//
// `tokenize` knows nothing of the page (the matching of `begin` and `end`, `matchAt`, uses it as
// well). It never fails: what the compiler would reject (an unterminated string or comment, a stray
// character) still gets a token, so that the tokens cover the source with no gaps.

// The reserved words (docs/spec/lexical.md 3.3), in lower case
const RESERVED = new Set(
  (
    "and array as asm begin case class const constructor destructor dispinterface " +
    "div do downto else end except exports file finalization finally for function " +
    "goto if implementation in inherited initialization inline interface is label " +
    "library mod nil not object of or packed procedure program property raise " +
    "record repeat resourcestring set shl shr string then threadvar to try type " +
    "unit until uses var while with xor"
  ).split(" "),
);

// The kinds of the tokens that are colored; the others ("identifier", "symbol", "space", and
// HTML's "text") are plain text
export const COLORED = ["keyword", "string", "comment", "directive", "number"];

const isLetter = (c) => (c >= "a" && c <= "z") || (c >= "A" && c <= "Z") || c === "_";
const isDigit = (c) => c >= "0" && c <= "9";
const isWord = (c) => isLetter(c) || isDigit(c);
const isHex = (c) => isDigit(c) || (c >= "a" && c <= "f") || (c >= "A" && c <= "F");
const isBinary = (c) => c === "0" || c === "1";
const isSpace = (c) => c === " " || c === "\t" || c === "\v" || c === "\f" || c === "\r" || c === "\n";
const isBlank = (c) => c === " " || c === "\t" || c === "\v" || c === "\f";
// Whether `#` at `i` starts a character code: a digit, `$` or `%` follows it (3.4, 3.5)
const isCodeStart = (text, i) => text[i] === "#" && (isDigit(text[i + 1] ?? "") || text[i + 1] === "$" || text[i + 1] === "%");

// The tokens of `text`, in order and covering it: { kind, start, end } with the offsets in UTF-16
// code units. The kind is one of COLORED, "identifier", "symbol" or "space".
export function tokenize(text) {
  const tokens = [];
  const n = text.length;
  // The end of the line from `i`: the offset of its line break (or of the end)
  const lineEnd = (i) => {
    while (i < n && text[i] !== "\n" && text[i] !== "\r") {
      i++;
    }
    return i;
  };
  // The offset after the first `close` from `i`, or the end
  const until = (i, close) => {
    const at = text.indexOf(close, i);
    return at < 0 ? n : at + close.length;
  };
  // The offset after the digits of `isOf` from `i`, `_` included (3.6)
  const digits = (i, isOf) => {
    while (i < n && (isOf(text[i]) || text[i] === "_")) {
      i++;
    }
    return i;
  };
  let i = 0;
  // A byte order mark and a shebang open the file only (3.1)
  if (text.startsWith("\ufeff")) {
    tokens.push({ kind: "space", start: 0, end: 1 });
    i = 1;
  }
  if (text.startsWith("#!", i)) {
    tokens.push({ kind: "comment", start: i, end: lineEnd(i) });
    i = lineEnd(i);
  }
  while (i < n) {
    const start = i;
    const c = text[i];
    let kind;
    if (isSpace(c)) {
      kind = "space";
      while (i < n && isSpace(text[i])) {
        i++;
      }
    } else if (text.startsWith("//", i)) {
      kind = "comment";
      i = lineEnd(i);
    } else if (c === "{") {
      kind = text[i + 1] === "$" ? "directive" : "comment";
      i = until(i + 1, "}");
    } else if (text.startsWith("(*", i)) {
      kind = text[i + 2] === "$" ? "directive" : "comment";
      i = until(i + 2, "*)");
    } else if (c === "'" || isCodeStart(text, i)) {
      kind = "string";
      i = stringEnd(text, i, lineEnd);
    } else if (isDigit(c)) {
      kind = "number";
      i = digits(i, isDigit);
      if (text[i] === "." && isDigit(text[i + 1] ?? "")) {
        i = digits(i + 1, isDigit);
      }
      if ((text[i] === "e" || text[i] === "E") && exponent(text, i + 1)) {
        i = digits(text[i + 1] === "+" || text[i + 1] === "-" ? i + 2 : i + 1, isDigit);
      }
      // `123abc` is one token, which the compiler rejects (3.6)
      while (i < n && isWord(text[i])) {
        i++;
      }
    } else if ((c === "$" && isHex(text[i + 1] ?? "")) || (c === "%" && isBinary(text[i + 1] ?? ""))) {
      kind = "number";
      i = digits(i + 1, c === "$" ? isHex : isBinary);
      while (i < n && isWord(text[i])) {
        i++;
      }
    } else if (isLetter(c) || (c === "&" && isLetter(text[i + 1] ?? ""))) {
      // `&begin` is an identifier (3.2)
      i++;
      while (i < n && isWord(text[i])) {
        i++;
      }
      kind = c !== "&" && RESERVED.has(text.slice(start, i).toLowerCase()) ? "keyword" : "identifier";
    } else {
      kind = "symbol";
      i++;
    }
    tokens.push({ kind, start, end: i });
  }
  return tokens;
}

// Whether an exponent's digits follow from `i` (after `e`): a digit, or a sign and a digit
function exponent(text, i) {
  const c = text[i] === "+" || text[i] === "-" ? text[i + 1] : text[i];
  return c !== undefined && isDigit(c);
}

// The end of the string literal from `i` (3.5): its elements `'…'`, `#<number>` and the
// multi-line strings, with no spaces between them. An unterminated `'…'` ends at its line's end,
// an unterminated multi-line string at the end of the text.
function stringEnd(text, i, lineEnd) {
  const n = text.length;
  while (i < n) {
    if (isCodeStart(text, i)) {
      // The number of a character code, in the forms of 3.6
      const isOf = text[i + 1] === "$" ? isHex : text[i + 1] === "%" ? isBinary : isDigit;
      i += isOf === isDigit ? 1 : 2;
      while (i < n && (isOf(text[i]) || text[i] === "_")) {
        i++;
      }
    } else if (text[i] === "'") {
      let quotes = 0;
      while (text[i + quotes] === "'") {
        quotes++;
      }
      const end = lineEnd(i + quotes);
      if (quotes >= 3 && quotes % 2 === 1 && [...text.slice(i + quotes, end)].every(isBlank)) {
        i = multilineEnd(text, end, "'".repeat(quotes), lineEnd);
      } else {
        // `''` is a quote inside; the first single `'` closes, and the line's end when none does
        i++;
        let closed = false;
        while (i < n && text[i] !== "\n" && text[i] !== "\r") {
          if (text[i] === "'" && text[i + 1] === "'") {
            i += 2;
          } else if (text[i] === "'") {
            i++;
            closed = true;
            break;
          } else {
            i++;
          }
        }
        if (!closed) {
          return i;
        }
      }
    } else {
      break;
    }
  }
  return i;
}

// The end of a multi-line string whose opening line ends at `i`: after the first run of `close`
// on a line below, even after other text on that line (the compiler ends it there with E0009), or
// the end of the text
function multilineEnd(text, i, close, lineEnd) {
  const n = text.length;
  while (i < n) {
    // Past the line break
    i += text[i] === "\r" && text[i + 1] === "\n" ? 2 : 1;
    const end = lineEnd(i);
    const at = text.indexOf(close, i);
    if (at >= 0 && at + close.length <= end) {
      return at + close.length;
    }
    i = end;
  }
  return n;
}

// The coloring of the other files of the project (docs/spec/playground.md 6.1, M6-97): HTML,
// JavaScript and CSS, split by their own tokens into the same kinds as Pascal's. The splitting is
// not a full lexical analysis: it finds what is colored, and the tokens cover the text with no gaps
// as Pascal's do (an unterminated string or comment is still one token).

// Whether `text` has `word` (ASCII, in lower case) at `i`, the case of the ASCII letters ignored
// (`toLowerCase` of the whole text would move the offsets of some characters)
function asciiAt(text, i, word) {
  for (let k = 0; k < word.length; k++) {
    const c = text.charCodeAt(i + k);
    const lower = c >= 65 && c <= 90 ? c + 32 : c;
    if (lower !== word.charCodeAt(k)) {
      return false;
    }
  }
  return true;
}

// The offset of the first `word` (ASCII, in lower case) from `i` up to `end`, the case of the
// ASCII letters ignored, or `end`
function asciiIndexOf(text, word, i, end) {
  for (let at = text.indexOf(word[0], i); at >= 0 && at + word.length <= end; at = text.indexOf(word[0], at + 1)) {
    if (asciiAt(text, at, word)) {
      return at;
    }
  }
  return end;
}

// The offset after the first `close` from `i` up to `end`, or `end`
function untilIn(text, i, close, end) {
  const at = text.indexOf(close, i);
  return at < 0 || at + close.length > end ? end : at + close.length;
}

// The end of the line from `i` up to `end`: the offset of its line break (or `end`)
function lineEndIn(text, i, end) {
  while (i < end && text[i] !== "\n" && text[i] !== "\r") {
    i++;
  }
  return i;
}

// The end of a string in quotes from its opening quote at `i` up to `end`: after the same quote
// not escaped by `\`, or the end of its line when none closes it (JavaScript and CSS)
function quotedEnd(text, i, end) {
  const quote = text[i];
  i++;
  while (i < end && text[i] !== "\n" && text[i] !== "\r") {
    if (text[i] === "\\" && i + 1 < end && text[i + 1] !== "\n" && text[i + 1] !== "\r") {
      i += 2;
    } else if (text[i] === quote) {
      return i + 1;
    } else {
      i++;
    }
  }
  return i;
}

// The reserved words of JavaScript that are colored
const JS_RESERVED = new Set(
  (
    "break case catch class const continue debugger default delete do else export extends false " +
    "finally for function if import in instanceof let new null return static super switch this " +
    "throw true try typeof undefined var void while with yield async await of"
  ).split(" "),
);

const isJsStart = (c) => isLetter(c) || c === "$" || c > "\x7f";
const isJsPart = (c) => isJsStart(c) || isDigit(c);
const isOctal = (c) => c >= "0" && c <= "7";

// The tokens of the JavaScript in `text` from `start` up to `end` (a file, or the inside of an
// HTML script element), as tokenize gives them: the reserved words, the strings (a template literal
// with its `${…}` is one), the comments and the numbers are colored. A regular expression is not
// told apart (its `/` is a symbol).
export function tokenizeJs(text, start = 0, end = text.length) {
  const tokens = [];
  const digits = (i, isOf) => {
    while (i < end && (isOf(text[i]) || text[i] === "_")) {
      i++;
    }
    return i;
  };
  let i = start;
  while (i < end) {
    const from = i;
    const c = text[i];
    let kind;
    if (isSpace(c)) {
      kind = "space";
      while (i < end && isSpace(text[i])) {
        i++;
      }
    } else if (text.startsWith("//", i)) {
      kind = "comment";
      i = lineEndIn(text, i, end);
    } else if (text.startsWith("/*", i)) {
      kind = "comment";
      i = untilIn(text, i + 2, "*/", end);
    } else if (c === "'" || c === '"') {
      kind = "string";
      i = quotedEnd(text, i, end);
    } else if (c === "`") {
      kind = "string";
      i = templateEnd(text, i, end);
    } else if (isDigit(c) || (c === "." && isDigit(text[i + 1] ?? ""))) {
      kind = "number";
      const radix = c === "0" ? (text[i + 1] ?? "").toLowerCase() : "";
      if (radix === "x" || radix === "o" || radix === "b") {
        i = digits(i + 2, radix === "x" ? isHex : radix === "o" ? isOctal : isBinary);
      } else {
        i = digits(i, isDigit);
        if (text[i] === "." && isDigit(text[i + 1] ?? "")) {
          i = digits(i + 1, isDigit);
        }
        if ((text[i] === "e" || text[i] === "E") && exponent(text, i + 1)) {
          i = digits(text[i + 1] === "+" || text[i + 1] === "-" ? i + 2 : i + 1, isDigit);
        }
      }
      if (i < end && text[i] === "n") {
        i++;
      }
    } else if (isJsStart(c)) {
      i++;
      while (i < end && isJsPart(text[i])) {
        i++;
      }
      kind = JS_RESERVED.has(text.slice(from, i)) ? "keyword" : "identifier";
    } else {
      kind = "symbol";
      i++;
    }
    tokens.push({ kind, start: from, end: Math.min(i, end) });
    i = Math.min(i, end);
  }
  return tokens;
}

// The end of a template literal from its `` ` `` at `i` up to `end`: after the `` ` `` not escaped
// by `\` outside its `${…}`, or `end`. In a `${…}` only the depth of `{` and `}` is counted.
function templateEnd(text, i, end) {
  let depth = 0;
  i++;
  while (i < end) {
    const c = text[i];
    if (depth === 0) {
      if (c === "\\") {
        i += 2;
        continue;
      }
      if (c === "`") {
        return i + 1;
      }
      if (c === "$" && text[i + 1] === "{") {
        depth = 1;
        i += 2;
        continue;
      }
    } else if (c === "{") {
      depth++;
    } else if (c === "}") {
      depth--;
    }
    i++;
  }
  return end;
}

const isCssNameStart = (c) => isAsciiLetter(c) || c === "-";
const isCssName = (c) => isWord(c) || c === "-";

// The tokens of the CSS in `text` from `start` up to `end` (a file, or the inside of an HTML
// style element), as tokenize gives them: the comments, the strings, the at-rules (`directive`), the
// names of the properties (`keyword`), and in a declaration's value the numbers with their units
// and the colors in hex (`number`). The selectors are not colored.
export function tokenizeCss(text, start = 0, end = text.length) {
  const tokens = [];
  // Whether the tokens are in a declaration's value (from its `:` up to `;` or `}`), and the
  // offset of the `:` of the property name just found
  let inValue = false;
  let colon = -1;
  // The last look ahead of opensBlock: the offset where it stopped and its answer. A look ahead
  // from before that offset stops there too (the words of a long selector look once).
  let ahead = { at: -1, opens: false };
  let i = start;
  while (i < end) {
    const from = i;
    const c = text[i];
    let kind;
    if (isSpace(c)) {
      kind = "space";
      while (i < end && isSpace(text[i])) {
        i++;
      }
    } else if (text.startsWith("/*", i)) {
      kind = "comment";
      i = untilIn(text, i + 2, "*/", end);
    } else if (c === "'" || c === '"') {
      kind = "string";
      i = quotedEnd(text, i, end);
    } else if (c === "@" && isCssName(text[i + 1] ?? "")) {
      kind = "directive";
      i++;
      while (i < end && isCssName(text[i])) {
        i++;
      }
    } else if (inValue && (isDigit(c) || (c === "." && isDigit(text[i + 1] ?? "")))) {
      // A number with its unit (`12px`, `1.5em`, `50%`)
      kind = "number";
      while (i < end && isDigit(text[i])) {
        i++;
      }
      if (text[i] === "." && isDigit(text[i + 1] ?? "")) {
        i++;
        while (i < end && isDigit(text[i])) {
          i++;
        }
      }
      while (i < end && (isLetter(text[i]) || text[i] === "%")) {
        i++;
      }
    } else if (inValue && c === "#" && isHex(text[i + 1] ?? "")) {
      kind = "number";
      i++;
      while (i < end && isHex(text[i])) {
        i++;
      }
    } else if ((isCssNameStart(c) && !(c === "-" && (isDigit(text[i + 1] ?? "") || text[i + 1] === "."))) || isDigit(c)) {
      // A word: a property's name when a `:` follows it and no `{` comes before its declaration
      // ends (`a:hover {` is a selector)
      i++;
      while (i < end && isCssName(text[i])) {
        i++;
      }
      kind = "identifier";
      if (!inValue && isCssNameStart(c)) {
        let at = i;
        while (at < end && isSpace(text[at])) {
          at++;
        }
        if (text[at] === ":" && at < end) {
          if (at + 1 > ahead.at) {
            ahead = opensBlock(text, at + 1, end);
          }
          if (!ahead.opens) {
            kind = "keyword";
            colon = at;
          }
        }
      }
    } else {
      kind = "symbol";
      if (from === colon) {
        inValue = true;
        colon = -1;
      } else if (c === ";" || c === "}" || c === "{") {
        inValue = false;
      }
      i++;
    }
    tokens.push({ kind, start: from, end: i });
  }
  return tokens;
}

// Whether the first `;`, `}` or `{` from `i` up to `end` (past the strings and the comments) is
// `{` (false at none), with the offset of that character (or `end`): `{ at, opens }`
function opensBlock(text, i, end) {
  while (i < end) {
    const c = text[i];
    if (c === "{" || c === ";" || c === "}") {
      return { at: i, opens: c === "{" };
    }
    if (c === "'" || c === '"') {
      i = quotedEnd(text, i, end);
    } else if (text.startsWith("/*", i)) {
      i = untilIn(text, i + 2, "*/", end);
    } else {
      i++;
    }
  }
  return { at: end, opens: false };
}

const isAsciiLetter = (c) => (c >= "a" && c <= "z") || (c >= "A" && c <= "Z");
const isTagName = (c) => isAsciiLetter(c) || isDigit(c) || c === "-";
const isAsciiAlnum = (c) => isAsciiLetter(c) || isDigit(c);

// The end of a character reference at `i` (`&amp;`, `&#123;`, `&#x1F;`), or -1 when `&` there
// starts none
function referenceEnd(text, i) {
  let at = i + 1;
  let isOf = isAsciiAlnum;
  if (text[at] === "#") {
    at++;
    isOf = text[at] === "x" || text[at] === "X" ? isHex : isDigit;
    if (isOf === isHex) {
      at++;
    }
  }
  const first = at;
  while (at < text.length && isOf(text[at])) {
    at++;
  }
  return at > first && text[at] === ";" ? at + 1 : -1;
}

// The tokens of the HTML in `text`, as tokenize gives them: the starts (`<div`, `</div`) and the
// ends (`>`, `/>`) of the tags are `keyword`, the values of the attributes in quotes `string`, the
// comments `comment`, `<!DOCTYPE …>` `directive` and the character references `number`. The
// inside of a script element is split as JavaScript and that of a style element as CSS. (This
// file is put in a script element of playground.html as it is: no HTML of a script element nor of
// a comment is spelled out in it.)
export function tokenizeHtml(text) {
  const tokens = [];
  const n = text.length;
  const push = (kind, start, end) => tokens.push({ kind, start, end });
  let i = 0;
  while (i < n) {
    const from = i;
    const c = text[i];
    const reference = c === "&" ? referenceEnd(text, i) : -1;
    if (text.startsWith("\x3c!--", i)) {
      i = untilIn(text, i + 4, "-->", n);
      push("comment", from, i);
    } else if (asciiAt(text, i, "<!doctype")) {
      i = untilIn(text, i, ">", n);
      push("directive", from, i);
    } else if (c === "<" && (isAsciiLetter(text[i + 1] ?? "") || (text[i + 1] === "/" && isAsciiLetter(text[i + 2] ?? "")))) {
      const closing = text[i + 1] === "/";
      i += closing ? 2 : 1;
      const nameStart = i;
      while (i < n && isTagName(text[i])) {
        i++;
      }
      const name = text.slice(nameStart, i).toLowerCase();
      push("keyword", from, i);
      i = tagEnd(text, i, push);
      // The inside of a script or a style element, up to its end tag (or the end of the text)
      if (!closing && text[i - 1] === ">" && (name === "script" || name === "style")) {
        const inner = asciiIndexOf(text, `</${name}`, i, n);
        if (inner > i) {
          const split = name === "script" ? tokenizeJs : tokenizeCss;
          // One at a time: a long script has more tokens than a call takes arguments
          for (const token of split(text, i, inner)) {
            tokens.push(token);
          }
        }
        i = inner;
      }
    } else if (reference > 0) {
      i = reference;
      push("number", from, i);
    } else {
      // Text up to the next `<` or `&` (one character at least)
      i++;
      while (i < n && text[i] !== "<" && text[i] !== "&") {
        i++;
      }
      push("text", from, i);
    }
  }
  return tokens;
}

// The rest of a tag from `i` (after its name): its attributes and its end `>` or `/>`, pushed by
// `push`. The offset after the end, or the end of the text. A `>` in quotes does not end it.
function tagEnd(text, i, push) {
  const n = text.length;
  while (i < n) {
    const from = i;
    const c = text[i];
    if (c === ">") {
      push("keyword", from, i + 1);
      return i + 1;
    }
    if (c === "/" && text[i + 1] === ">") {
      push("keyword", from, i + 2);
      return i + 2;
    }
    if (isSpace(c)) {
      while (i < n && isSpace(text[i])) {
        i++;
      }
      push("space", from, i);
    } else if (c === '"' || c === "'") {
      i = untilIn(text, i + 1, c, n);
      push("string", from, i);
    } else if (c === "=" || c === "/") {
      i++;
      push("symbol", from, i);
    } else {
      // An attribute's name, or a value not in quotes
      while (i < n && !isSpace(text[i]) && !"=>\"'".includes(text[i]) && !(text[i] === "/" && text[i + 1] === ">")) {
        i++;
      }
      push("identifier", from, i);
    }
  }
  return n;
}

// How each language is split
const SPLITTERS = { pascal: tokenize, html: tokenizeHtml, javascript: tokenizeJs, css: tokenizeCss };

// The tokens of the last text split, and its language: the caret moving over a text that did not
// change splits it once (`matchAt` and `paint` both want its tokens)
let lastText = null;
let lastLanguage = null;
let lastTokens = [];
function tokensOf(text, language = "pascal") {
  if (text !== lastText || language !== lastLanguage) {
    lastTokens = SPLITTERS[language](text);
    lastText = text;
    lastLanguage = language;
  }
  return lastTokens;
}

// The words that open a block closed by `end`, and the word that opens one closed by `until`
// (docs/spec/playground.md 6.9). `class`, `object`, `interface` and `dispinterface` open one only
// as a type's body (after `=`), and `record`, `class` and the others not as a constraint of a
// type parameter or a forward declaration.
const END_OPENERS = new Set(["begin", "case", "try", "asm", "record", "class", "object", "interface", "dispinterface"]);
const TYPE_BODIES = new Set(["class", "object", "interface", "dispinterface"]);
// The brackets, each with its partner
const BRACKETS = { "(": ")", "[": "]" };
const CLOSERS = { ")": "(", "]": "[" };

// The token pairs of `tokens` over `text`: a Map from the index of each token of a pair to the
// index of its partner. Comments, directives and strings are not counted (they are tokens of
// their own). A closer with no opener, and an opener with no closer, are in no pair; a closer
// closes the innermost opener of its kind, leaving those opened after it with no partner.
function pairsOf(text, tokens) {
  const words = [];
  const brackets = [];
  const pairs = new Map();
  // The significant tokens: the index of each, and their lower-case text
  const sig = [];
  for (const [k, t] of tokens.entries()) {
    if (t.kind === "keyword" || t.kind === "identifier" || t.kind === "symbol" || t.kind === "string" || t.kind === "number") {
      sig.push(k);
    }
  }
  const textOf = (s) => (s >= 0 && s < sig.length ? text.slice(tokens[sig[s]].start, tokens[sig[s]].end).toLowerCase() : "");
  const isKeyword = (s) => s >= 0 && s < sig.length && tokens[sig[s]].kind === "keyword";
  // The significant token after a group in brackets that opens at `s` (or `s` itself)
  const skipGroup = (s) => {
    if (textOf(s) !== "(") {
      return s;
    }
    let depth = 0;
    for (; s < sig.length; s++) {
      const c = textOf(s);
      if (c === "(") {
        depth++;
      } else if (c === ")" && --depth === 0) {
        return s + 1;
      }
    }
    return s;
  };
  // Whether the word at `s` opens a block
  const opens = (s, word) => {
    if (word === "case") {
      // A variant part of a record ends with the record's `end`
      return words.length === 0 || words.at(-1).word !== "record";
    }
    if (word !== "record" && !TYPE_BODIES.has(word)) {
      return true;
    }
    if (TYPE_BODIES.has(word) && textOf(s - 1) !== "=" && !(isKeyword(s - 1) && textOf(s - 1) === "packed")) {
      return false;
    }
    // `class of`, a forward declaration `class;` or `class(TBase);`, a constraint `<T: record>`
    const next = textOf(word === "record" ? s + 1 : skipGroup(s + 1));
    return !(next === "of" || next === ";" || next === ">" || next === "," || next === ")" || next === "");
  };
  // Pairs the closer at `k` with the innermost opener on `stack` that `fits`
  const close = (stack, k, fits) => {
    for (let d = stack.length - 1; d >= 0; d--) {
      if (fits(stack[d])) {
        pairs.set(k, stack[d].k);
        pairs.set(stack[d].k, k);
        stack.length = d;
        return;
      }
    }
  };
  for (const [s, k] of sig.entries()) {
    const word = textOf(s);
    if (tokens[k].kind === "symbol") {
      if (word in BRACKETS) {
        brackets.push({ k, word });
      } else if (word in CLOSERS) {
        close(brackets, k, (o) => o.word === CLOSERS[word]);
      }
    } else if (tokens[k].kind === "keyword") {
      if (word === "end") {
        close(words, k, (o) => o.word !== "repeat");
      } else if (word === "until") {
        close(words, k, (o) => o.word === "repeat");
      } else if ((word === "repeat" || END_OPENERS.has(word)) && opens(s, word)) {
        words.push({ k, word });
      }
    }
  }
  return pairs;
}

// The pairs of the last text asked for
let pairsText = null;
let lastPairs = new Map();

// The token at the caret `caret` of `text` that has a partner (docs/spec/playground.md 6.9), and
// its partner: `[{ start, end }, { start, end }]` with the offsets of the two tokens, or null.
// The token is the one the caret is in or before, else the one it is right after.
export function matchAt(text, caret) {
  const tokens = tokensOf(text);
  if (pairsText !== text) {
    lastPairs = pairsOf(text, tokens);
    pairsText = text;
  }
  // The first token that ends after the caret, and the one before it
  let low = 0;
  let high = tokens.length;
  while (low < high) {
    const mid = (low + high) >> 1;
    if (tokens[mid].end <= caret) {
      low = mid + 1;
    } else {
      high = mid;
    }
  }
  for (const k of [low, low - 1]) {
    if (k >= 0 && k < tokens.length && tokens[k].start <= caret && caret <= tokens[k].end && lastPairs.has(k)) {
      const partner = tokens[lastPairs.get(k)];
      return [
        { start: tokens[k].start, end: tokens[k].end },
        { start: partner.start, end: partner.end },
      ];
    }
  }
  return null;
}

// The colored lines of `text` in `language` (a key of SPLITTERS): one HTML string a line (the lines
// split at "\n", as a textarea's value has them), with a `span` of the class `hl-<kind>` for each
// token of COLORED (a token over several lines has one on each). The tokens that start at an
// offset of `matched` (the pair of matchAt) have the class `hl-match` as well.
export function highlightLines(text, language = "pascal", matched = []) {
  const lines = [];
  let line = "";
  const add = (kind, part) => {
    if (part !== "") {
      line += kind === null ? escape(part) : `<span class="hl-${kind}">${escape(part)}</span>`;
    }
  };
  let plain = 0;
  const put = (kind, start, end) => {
    const parts = text.slice(start, end).split("\n");
    add(kind, parts[0]);
    for (const part of parts.slice(1)) {
      lines.push(line);
      line = "";
      add(kind, part);
    }
  };
  const starts = new Set(matched.map((range) => range.start));
  for (const { kind, start, end } of tokensOf(text, language)) {
    const colored = COLORED.includes(kind);
    if (colored || starts.has(start)) {
      put(null, plain, start);
      put(colored && starts.has(start) ? `${kind} hl-match` : colored ? kind : "match", start, end);
      plain = end;
    }
  }
  put(null, plain, text.length);
  lines.push(line);
  return lines;
}

const escape = (text) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

// The lines `code` shows, as highlightLines gave them
const shown = new WeakMap();

// Shows the colored `text` in `code` (an element under a `pre`): a `div` a line, each ending with
// "\n" (so the text of `code` is `text` and one "\n" more). Only the lines that changed since the
// last call are made again: a page that colors on every input stays fast on a long source.
// `language` is a key of SPLITTERS, or null for a file that is not colored. `matched` is the pair
// matchAt gave, or an empty array.
export function paint(code, text, language = "pascal", matched = []) {
  const next = language === null ? text.split("\n").map(escape) : highlightLines(text, language, matched);
  const last = shown.get(code) ?? [];
  if (last.length === 0) {
    code.replaceChildren();
  }
  // The lines the same at the start and at the end
  let head = 0;
  while (head < last.length && head < next.length && last[head] === next[head]) {
    head++;
  }
  let tail = 0;
  while (
    tail < last.length - head &&
    tail < next.length - head &&
    last[last.length - 1 - tail] === next[next.length - 1 - tail]
  ) {
    tail++;
  }
  const lines = code.children;
  for (let k = last.length - tail - 1; k >= head; k--) {
    lines[k].remove();
  }
  const before = lines[head] ?? null;
  for (let k = head; k < next.length - tail; k++) {
    const div = document.createElement("div");
    div.innerHTML = `${next[k]}\n`;
    code.insertBefore(div, before);
  }
  shown.set(code, next);
}

// The UTF-16 offset in `text` of the line `line` and the column `column` of a diagnostic's
// position (docs/spec/diagnostics.md 7): both from 1, the column counting Unicode scalar values,
// with a byte order mark at the start not counted (docs/spec/lexical.md 2). The lines split at
// "\n", as a textarea's value has them (the compiler counts a CR LF or a CR as one line break, as
// the field turns them into "\n"). A column past the end of its line is the line's end, and a
// line past the last one the end of the text.
export function offsetOf(text, line, column) {
  let start = 0;
  for (let k = 1; k < line; k++) {
    const at = text.indexOf("\n", start);
    if (at < 0) {
      return text.length;
    }
    start = at + 1;
  }
  const end = text.indexOf("\n", start) < 0 ? text.length : text.indexOf("\n", start);
  let i = start === 0 && text.startsWith("\ufeff") ? 1 : start;
  for (let c = 1; c < column && i < end; c++) {
    i += text.codePointAt(i) > 0xffff ? 2 : 1;
  }
  return Math.min(i, end);
}

// The order of the severities: on a character under two marks, the more severe one is drawn
const RANK = { note: 1, warning: 2, error: 3 };

// Shows the underlines of `marks` over `text` in `code` (an element under a `pre` that lies over
// the field, its text transparent; docs/spec/playground.md 6.8): a `div` a line up to the last
// line with a mark, the text of each mark in a `span` of the classes `mark` and
// `mark-<severity>` with `data-mark` its `id`. A mark is `{ start, end, severity, id }` with the
// offsets of offsetOf; one that is empty underlines the character after it, or a space after the
// end of its line.
export function paintMarks(code, text, marks) {
  if (marks.length === 0) {
    if (code.firstChild !== null) {
      code.replaceChildren();
    }
    return;
  }
  const lines = text.split("\n");
  const starts = [];
  let at = 0;
  for (const line of lines) {
    starts.push(at);
    at += line.length + 1;
  }
  // The index of the line of `offset`: the last one that starts at it or before
  const lineOf = (offset) => {
    let low = 0;
    let high = lines.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (starts[mid] <= offset) {
        low = mid;
      } else {
        high = mid - 1;
      }
    }
    return low;
  };
  // For each line with a mark, the mark of each of its UTF-16 units and of the space after it
  const owners = new Map();
  const own = (k, from, to, mark) => {
    if (!owners.has(k)) {
      owners.set(k, new Array(lines[k].length + 1).fill(null));
    }
    const owner = owners.get(k);
    for (let i = from; i < to; i++) {
      if (owner[i] === null || RANK[mark.severity] > RANK[owner[i].severity]) {
        owner[i] = mark;
      }
    }
  };
  for (const mark of marks) {
    if (mark.end <= mark.start) {
      const k = lineOf(mark.start);
      const from = mark.start - starts[k];
      own(k, from, from + (from < lines[k].length && text.codePointAt(mark.start) > 0xffff ? 2 : 1), mark);
      continue;
    }
    for (let k = lineOf(mark.start); k < lines.length && starts[k] < mark.end; k++) {
      const from = Math.max(mark.start - starts[k], 0);
      const to = Math.min(mark.end - starts[k], lines[k].length);
      if (from < to) {
        own(k, from, to, mark);
      }
    }
  }
  const last = Math.max(...owners.keys());
  const html = [];
  for (let k = 0; k <= last; k++) {
    const owner = owners.get(k);
    if (owner === undefined) {
      html.push("");
      continue;
    }
    // The line's text, with the space after it when a mark has it
    const line = owner[lines[k].length] === null ? lines[k] : `${lines[k]} `;
    let out = "";
    let i = 0;
    while (i < line.length) {
      let j = i + 1;
      while (j < line.length && owner[j] === owner[i]) {
        j++;
      }
      const part = escape(line.slice(i, j));
      const mark = owner[i];
      out += mark === null ? part : `<span class="mark mark-${mark.severity}" data-mark="${mark.id}">${part}</span>`;
      i = j;
    }
    html.push(out);
  }
  code.innerHTML = html.map((line) => `<div>${line}\n</div>`).join("");
}
