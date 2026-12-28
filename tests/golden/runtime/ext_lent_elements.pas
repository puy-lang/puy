// puy-test: test-ext
program ExtLentElements;

// An array or a record given to a function of an extension while one of its elements is lent
// raises EAliasError (docs/spec/types.md 3): the element would read as 0. What is not lent is
// given as ever.

uses
  System.SysUtils, Puy.Bytes, TestExt;

type
  TProc = reference to procedure;

var
  B, Other: TBytes;
  I32: TArray<Integer>;
  U64: TArray<UInt64>;
  S: TArray<Single>;
  M: TArray<TArray<Double>>;
  Names: TArray<string>;
  E: TEntry;
  Es: TArray<TEntry>;

procedure Try_(const Name: string; const Call: TProc);
begin
  Write(Name, ': ');
  try
    Call();
  except
    on X: EAliasError do
      WriteLn(X.ClassName, ': ', X.Message);
  end;
end;

procedure Bytes(var X: Byte);
begin
  X := 9;
  Try_('compare', procedure begin WriteLn(BytesCompare(B, [1, 0, 3])) end);
  // The extension is given the whole array, whatever part it uses
  Try_('beside', procedure begin WriteLn(BytesIndexOf(B, 1)) end);
  // Another reference to the same array
  var Same := B;
  Try_('same', procedure begin WriteLn(Checksum(Same)) end);
  Try_('other', procedure begin WriteLn(Checksum(Other)) end);
  Try_('copy', procedure begin WriteLn(Checksum(Copy(B, 0, 1))) end);
end;

procedure Int(var X: Integer);
begin
  X := 9;
  Try_('Integer', procedure begin WriteLn(SumInts(I32)) end);
  Try_('copied for a callback', procedure
    begin
      WriteLn(Length(MapInts(function(V: Integer): Integer begin Result := V end, I32)));
    end);
end;

procedure Long(var X: UInt64);
begin
  Try_('UInt64', procedure begin WriteLn(Length(ReverseU64(U64))) end);
end;

procedure Real(var X: Single);
begin
  Try_('Single', procedure begin WriteLn(Length(ReverseSingles(S))) end);
end;

procedure Nested(var X: Double);
begin
  Try_('array in an array', procedure begin WriteLn(Length(Transpose(M))) end);
end;

procedure Str(var X: string);
begin
  Try_('string', procedure begin WriteLn(Length(UpperAll(Names))) end);
end;

procedure Data(var X: Byte);
begin
  Try_('TBytes in a record', procedure begin WriteLn(Describe(E)) end);
end;

procedure Span(var X: Integer);
begin
  Try_('array of records in a record', procedure begin WriteLn(Describe(E)) end);
end;

procedure Field(var X: Double);
begin
  Try_('record', procedure begin WriteLn(Describe(E)) end);
end;

begin
  B := [1, 2, 3];
  Other := [4, 5];
  Bytes(B[1]);
  WriteLn(BytesCompare(B, [1, 9, 3]), ' ', Checksum(B));
  I32 := [1, 2, 3];
  Int(I32[2]);
  WriteLn(SumInts(I32));
  U64 := [1, 2];
  Long(U64[0]);
  S := [1, 2];
  Real(S[1]);
  M := [[1, 2], [3, 4]];
  Nested(M[1][0]);
  Names := ['a', 'b'];
  Str(Names[0]);
  Es := MakeEntries(['x', 'y', 'z']);
  E := Es[2];
  Data(E.Data[1]);
  Span(E.Spans[1].Length);
  Field(E.Size);
  WriteLn(Describe(E));
end.
