program AppendOwn;

// Appending to a string place whose operands call no code (S := S + X; types.md 9.1): the
// compiler takes no copy of the place first (bytecode.md 2.4, M5-268), so the append must still
// leave every other reference to the old string alone, append a string to itself, grow a UTF-16
// string, and forget the hash a dictionary remembered for the old content.

uses System.Generics.Collections;

type
  TBox = class
    S: string;
    U: UTF8String;
  end;

var
  G, Saved: string;
  Box: TBox;
  I: Integer;
  D: TDictionary<string, Integer>;

procedure Local;
var
  S, T, X: string;
  U, V: UTF8String;
  J: Integer;
begin
  S := '';
  for J := 1 to 40 do
    S := S + 'a';
  T := S;
  X := 'b';
  S := S + X;
  WriteLn(Length(S), ' ', Length(T), ' ', S[41]);
  S := S + S;
  WriteLn(Length(S), ' ', S[42], ' ', S[82]);
  T := S;
  S := S + 'é' + X + 'é';
  for J := 1 to 3 do
    S := S + 'c';
  WriteLn(Length(S), ' ', Length(T), ' ', Copy(S, 82, 7));
  U := 'u';
  for J := 1 to 40 do
    U := U + 'v';
  V := U;
  U := U + 'w';
  WriteLn(Length(U), ' ', Length(V));
end;

begin
  Local;
  G := 'g';
  for I := 1 to 40 do
    G := G + 'h';
  Saved := G;
  G := G + 'i';
  WriteLn(Length(G), ' ', Length(Saved));

  Box := TBox.Create;
  Box.S := 'k';
  for I := 1 to 40 do
    Box.S := Box.S + 'l';
  Saved := Box.S;
  Box.S := Box.S + 'm';
  WriteLn(Length(Box.S), ' ', Length(Saved), ' ', Box.S[42]);
  Box.U := 'n';
  Box.U := Box.U + 'o';
  WriteLn(Box.U);
  Box.Free;

  D := TDictionary<string, Integer>.Create;
  G := '';
  for I := 1 to 40 do
    G := G + 'k';
  D.Add(G + 'k', 1);
  WriteLn(D.ContainsKey(G));
  G := G + 'k';
  WriteLn(D.ContainsKey(G));
  D.AddOrSetValue(G, 2);
  WriteLn(D[G], ' ', D.Count);
  D.Free;
end.
