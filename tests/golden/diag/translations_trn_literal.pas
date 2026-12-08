program TranslationsTrnLiteral;

// The texts of TrN must be made of string literals (E0782; Puy.Translations README 6): a literal,
// literals joined with + (control strings included), in parentheses or not, are accepted; a
// named constant, a resourcestring, a variable or a call is reported, for each such argument and
// in both overloads. N may be any expression.

uses
  System.SysUtils, Puy.Translations;

const
  SFile = '%d file';

resourcestring
  SHello = 'Hello';

var
  S: string;
  N: Int64;

begin
  S := 'x';
  N := 2;
  WriteLn(TrN('%d file', '%d files', N));
  WriteLn(TrN('%d file'#10 + #13, ('%d files' + #10), N * 2));
  WriteLn(TrN('menu', '%d item', '%d items', Length(S)));
  WriteLn(TrN(SFile, '%d files', N));
  WriteLn(TrN(SHello, SHello, N));
  WriteLn(TrN(S, 'b' + S, N));
  WriteLn(TrN(UpperCase('ctx'), 'a', 'b', N));
end.
