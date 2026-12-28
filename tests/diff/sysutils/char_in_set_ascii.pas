program CharInSetAscii;

// CharInSet on ASCII only: Delphi uses a set of AnsiChar, so non-ASCII results differ.
// Non-ASCII membership is covered in golden/runtime/char_in_set.

uses System.SysUtils;

var
  C: Char;
  Digits: TSysCharSet;
begin
  C := 'm';
  WriteLn(CharInSet(C, ['a'..'z']));
  WriteLn(CharInSet(C, ['A'..'Z']));
  Digits := ['0'..'9'];
  WriteLn(CharInSet('5', Digits));
  WriteLn(CharInSet(C, []));
end.
