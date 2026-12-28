program StringCutEnd;

// Cutting the end off a string with SetLength or Delete works in place when the place holds the
// only reference (types.md 9.1). Every other reference to the value must keep it (a variable, a
// literal, a one-character string of the shared table, a dictionary key), and the string must
// compare, hash and grow as a new one would, in place, in a buffer, in UTF-16 and as UTF8String.

uses System.SysUtils, System.Generics.Collections;

const
  Lit = 'a literal longer than thirty characters, so it has a buffer';

var
  Dict: TDictionary<string, Integer>;
  UDict: TDictionary<UTF8String, Integer>;
  S, T: string;
  U, V: UTF8String;
  I, N: Integer;

function Literal: string;
begin
  Result := Lit;
  SetLength(Result, 9);
end;

procedure ByValue(X: string);
begin
  Delete(X, 3, MaxInt);
  WriteLn(X, ' ', Length(X));
end;

procedure ByConst(const X: string);
begin
  SetLength(S, 2);
  WriteLn(X, ' ', S);
end;

function Found(const K: string): string;
begin
  if Dict.TryGetValue(K, N) then Result := IntToStr(N) else Result := '-';
end;

function FoundU(const K: UTF8String): string;
begin
  if UDict.TryGetValue(K, N) then Result := IntToStr(N) else Result := '-';
end;

begin
  // Another reference keeps the value
  S := StringOfChar('x', 40);
  T := S;
  SetLength(S, 3);
  WriteLn(S, ' ', Length(T));
  Delete(T, 5, 100);
  WriteLn(S, ' ', T);
  for I := 1 to 2 do
    WriteLn(Literal);
  for I := 1 to 2 do
  begin
    S := 'abc';
    Delete(S, 3, 1);
    WriteLn(S);
  end;
  S := IntToStr(42);
  SetLength(S, 1);
  WriteLn(S, ' ', IntToStr(42));
  S := 'value';
  ByValue(S);
  WriteLn(S);
  S := 'con' + IntToStr(1000);
  ByConst(S);

  // Down to nothing, and grown again
  S := 'ab' + IntToStr(1000);
  SetLength(S, 0);
  WriteLn('[', S, ']', S = '');
  S := S + 'cd';
  Delete(S, 1, 2);
  WriteLn('[', S, ']', S = '');

  // A remembered hash does not outlive the cut
  Dict := TDictionary<string, Integer>.Create;
  Dict.Add('ab', 1);
  Dict.Add('abc', 2);
  Dict.Add('é', 3);
  Dict.Add(StringOfChar('k', 40), 4);
  S := 'ab' + Char(Ord('c'));
  Write(Found(S));
  SetLength(S, 2);
  Write(' ', Found(S));
  S := S + 'c';
  Write(' ', Found(S));
  S := 'éa' + Char(Ord('b'));
  Write(' ', Found(S));
  Delete(S, 2, 2);
  Write(' ', Found(S));
  // What is left of a UTF-16 string is all ASCII: equal to the one-byte form
  S := 'ab' + Char($E9);
  Write(' ', Found(S));
  SetLength(S, 2);
  WriteLn(' ', Found(S), ' ', S = 'ab', ' ', S < 'abc');
  // A key added and then cut in the variable stays in the dictionary
  S := StringOfChar('k', 41);
  Dict.Add(S, 5);
  SetLength(S, 40);
  WriteLn(Found(S), ' ', Found(S + 'k'));
  Dict.Free;

  // UTF-16: a cut between the two halves of a surrogate pair keeps the first
  S := 'x' + #$D83D#$DE00;
  SetLength(S, 2);
  WriteLn(Length(S), ' ', Ord(S[2]) = $D83D);
  S := S + #$DE00;
  WriteLn(S);

  // UTF8String: bytes, never inside a character
  UDict := TDictionary<UTF8String, Integer>.Create;
  UDict.Add('é', 1);
  UDict.Add('éa', 2);
  U := UTF8String('é') + UTF8String('a');
  V := U;
  Write(FoundU(U));
  SetLength(U, 2);
  WriteLn(' ', FoundU(U), ' ', U, ' ', V);
  V := V + 'b';
  Write(FoundU(V));
  Delete(V, 4, 1);
  WriteLn(' ', FoundU(V));
  try
    SetLength(V, 1);
  except
    on E: EEncodingError do WriteLn(E.ClassName, ' ', V);
  end;
  try
    Delete(V, 2, 5);
  except
    on E: EEncodingError do WriteLn(E.ClassName, ' ', V);
  end;
  UDict.Free;
end.
