program LendSharedOpenArray;

// Writing an element of a dynamic array passed to a `var` open array parameter copies nothing,
// also when another parameter holds the array (bytecode.md 2.9, `UniqueVal`), so an element
// lent to a `var` parameter of a call in progress refuses only what touches it. A static array
// with other references would be copied, which a lent element does refuse.

uses System.SysUtils;

var
  S: TArray<string>;

procedure Write2(var A: array of string; const B: array of string; I: Integer);
begin
  try
    A[I] := 'w' + B[2];
  except
    on E: EAliasError do
      WriteLn(E.Message);
  end;
end;

procedure Lent(var X: string);
begin
  Write2(S, S, 0);
  Write2(S, S, 1);
  X := X + '!';
end;

begin
  S := ['a', 'b', 'c'];
  Lent(S[1]);
  WriteLn(S[0], ' ', S[1], ' ', S[2]);
end.
