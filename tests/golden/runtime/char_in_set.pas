program CharInSetCases;

// Compare CharInSet with direct membership across UTF-16 code units,
// including a lone high surrogate and a character with the low byte of 'B'.

uses System.SysUtils;

const
  Digits = ['0'..'9'];
var
  C: Char;
  S: TSysCharSet;
begin
  C := 'm';
  WriteLn(CharInSet(C, ['a'..'z']), ' ', C in ['a'..'z']);
  C := 'A';
  WriteLn(CharInSet(C, ['a'..'z']), ' ', C in ['a'..'z']);
  C := '5';
  WriteLn(CharInSet(C, Digits), ' ', C in Digits);
  WriteLn(CharInSet(C, []), ' ', C in []);
  S := ['é', 'あ', #$D800];
  C := 'é';
  WriteLn(CharInSet(C, S), ' ', C in S);
  C := 'あ';
  WriteLn(CharInSet(C, S), ' ', C in S);
  C := 'B';
  WriteLn(CharInSet(C, S), ' ', C in S);
  C := #$D800;
  WriteLn(CharInSet(C, S), ' ', C in S);
end.
