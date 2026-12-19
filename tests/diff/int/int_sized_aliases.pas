program IntSizedAliases;

// Int8 .. UInt32 are the same types as ShortInt, SmallInt, Integer, Byte, Word and Cardinal
// (semantics.md 2.1): var parameters and overload resolution take one for the other, and High /
// Low, SizeOf and TypeInfo are the same

procedure Show(X: ShortInt); overload;
begin
  WriteLn('ShortInt ', X);
end;

procedure Show(X: SmallInt); overload;
begin
  WriteLn('SmallInt ', X);
end;

procedure Show(X: Integer); overload;
begin
  WriteLn('Integer ', X);
end;

procedure Show(X: Byte); overload;
begin
  WriteLn('Byte ', X);
end;

procedure Show(X: Word); overload;
begin
  WriteLn('Word ', X);
end;

procedure Show(X: Cardinal); overload;
begin
  WriteLn('Cardinal ', X);
end;

procedure Bump(var X: UInt16);
begin
  Inc(X);
end;

procedure BumpAll(var P: ShortInt; var Q: Int16; var R: Integer; var T: UInt8;
  var U: Word; var V: UInt32);
begin
  Inc(P);
  Inc(Q);
  Inc(R);
  Inc(T);
  Inc(U);
  Inc(V);
end;

function Twice(X: Int32): Int32;
begin
  Result := X * 2;
end;

var
  A: Int8;
  B: Int16;
  C: Int32;
  D: UInt8;
  E: UInt16;
  F: UInt32;
  S: ShortInt;
  W: Word;
  L: LongInt;
  G: Cardinal;
begin
  A := -5;
  B := -300;
  C := -70000;
  D := 200;
  E := 60000;
  F := 4000000000;
  Show(A);
  Show(B);
  Show(C);
  Show(D);
  Show(E);
  Show(F);
  S := A;
  A := S;
  W := E;
  Bump(W);
  E := W;
  L := C;
  C := Twice(L);
  G := F;
  F := G;
  WriteLn(S, ' ', A, ' ', W, ' ', E, ' ', C, ' ', F);
  BumpAll(A, B, C, D, E, G);
  WriteLn(A, ' ', B, ' ', C, ' ', D, ' ', E, ' ', G);
  WriteLn(Low(Int8), ' ', High(Int8), ' ', Low(Int16), ' ', High(Int16));
  WriteLn(Low(Int32), ' ', High(Int32));
  WriteLn(Low(UInt8), ' ', High(UInt8), ' ', Low(UInt16), ' ', High(UInt16));
  WriteLn(Low(UInt32), ' ', High(UInt32));
  WriteLn(SizeOf(Int8), ' ', SizeOf(Int16), ' ', SizeOf(Int32), ' ', SizeOf(UInt8), ' ',
    SizeOf(UInt16), ' ', SizeOf(UInt32));
  WriteLn(TypeInfo(Int8) = TypeInfo(ShortInt), ' ', TypeInfo(Int16) = TypeInfo(SmallInt), ' ',
    TypeInfo(Int32) = TypeInfo(Integer));
  WriteLn(TypeInfo(UInt8) = TypeInfo(Byte), ' ', TypeInfo(UInt16) = TypeInfo(Word), ' ',
    TypeInfo(UInt32) = TypeInfo(Cardinal));
end.
