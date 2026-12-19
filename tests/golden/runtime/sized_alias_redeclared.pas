program SizedAliasRedeclared;

// Int32 and UInt16 are names of System, so a program may declare its own types of the same
// names, which hide them (semantics.md 2.1)

type
  Int32 = string;
  UInt16 = record
    Lo, Hi: Byte;
  end;

var
  S: Int32;
  W: UInt16;
begin
  S := 'text';
  W.Lo := 1;
  W.Hi := 2;
  WriteLn(S, ' ', W.Lo, ' ', W.Hi, ' ', SizeOf(System.UInt16));
end.
