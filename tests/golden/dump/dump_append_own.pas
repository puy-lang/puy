program DumpAppendOwn;

// The code of `S := S + X` (types.md 9.1, bytecode.md 2.4; M5-268): when no operand calls code,
// no counted copy of the place is taken and the append is `AppendStr S, S, X` (a local, a global,
// an instance's field, a `UTF8String`); an operand that calls code keeps the copy, as it may
// change the place.

type
  TBox = class
    S: string;
  end;

var
  G: string;

function F: string;
begin
  Result := 'f';
end;

procedure P(Box: TBox; const X: string);
var
  S: string;
  U: UTF8String;
begin
  S := '';
  S := S + X;
  S := S + X + 'a';
  S := S + F;
  G := G + X;
  Box.S := Box.S + X;
  U := '';
  U := U + 'u';
  WriteLn(S, G, Box.S, U);
end;

var
  B: TBox;
begin
  B := TBox.Create;
  P(B, 'x');
  B.Free;
end.
