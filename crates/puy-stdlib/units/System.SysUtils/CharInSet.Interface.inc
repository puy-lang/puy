// Unlike Delphi's AnsiChar set, this set covers every UTF-16 code unit.
type
  /// A set of characters. It can hold every UTF-16 code unit, not only the first 256.
  TSysCharSet = set of Char;

/// `C in CharSet`.
function CharInSet(C: Char; const CharSet: TSysCharSet): Boolean;
