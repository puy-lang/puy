program SizedAliasNames;

// Diagnostics name Int8 .. UInt32 by the type they alias, as for LongInt (semantics.md 2.1)

var
  A: Int32;
  B: UInt8;
  C: Int16;
begin
  A := 'a';
  B := 300;
  C := 1.5;
  WriteLn(A, B, C);
end.
