program WriteTargetIndex;

// The index of a place that is written is evaluated too (semantics.md 3.1): a local variable
// written there, by TryStrToInt or a var argument inside the index, changes only what is read
// after it, never a value read before

uses
  System.Rtti,
  System.SysUtils;

type
  IThing = interface
    ['{5D0B7A0E-3C55-4B1D-8E0C-6A8D2B9F4E71}']
    procedure Touch;
  end;

  TThing = class(TInterfacedObject, IThing)
    procedure Touch;
  end;

  TText = reference to function(N: Integer): string;
  TInts = array[0..9] of Integer;
  TThings = array[0..9] of IThing;

  TRec = record
    Items: TInts;
  end;

  TBox = class
    F: TInts;
    D: TArray<Integer>;
    T: TThings;
    R: array[0..9] of TRec;
  end;

procedure TThing.Touch;
begin
end;

procedure Show(const Args: array of const);
var
  I: Integer;
begin
  for I := 0 to High(Args) do
  begin
    if I > 0 then
      Write(' ');
    Write(Args[I].ToString);
  end;
  WriteLn;
end;

procedure ShowTexts(const A: string; B: Integer; const C: string);
begin
  WriteLn(A, ' ', B, ' ', C);
end;

function Put(var X: Integer; V: Integer): Integer;
begin
  X := V;
  Result := V;
end;

function PutText(var X: string; const V: string): Integer;
begin
  X := V;
  Result := 5;
end;

function PutArray(var X: TArray<Integer>): Integer;
begin
  X := [9];
  Result := 5;
end;

function PutBox(var X: TBox; V: TBox): Integer;
begin
  X := V;
  Result := 5;
end;

// The target of TryStrToInt
procedure RunTryStrToInt;
var
  N: Integer;
  A: TInts;
  D: TArray<Integer>;
  C: TBox;
begin
  A := Default(TInts);
  SetLength(D, 10);
  C := TBox.Create;
  SetLength(C.D, 10);
  N := 1;
  Show([N, TryStrToInt('7', A[Ord(TryStrToInt('5', N))]), N]);
  N := 1;
  Show([N, TryStrToInt('7', D[Ord(TryStrToInt('5', N))]), N]);
  N := 1;
  Show([N, TryStrToInt('7', C.F[Ord(TryStrToInt('5', N))]), N]);
  N := 1;
  Show([N, TryStrToInt('7', C.D[Ord(TryStrToInt('5', N))]), N]);
  // An index in the middle of the place
  N := 1;
  Show([N, TryStrToInt('7', C.R[Ord(TryStrToInt('5', N))].Items[2]), N]);
  WriteLn(A[1], ' ', D[1], ' ', C.F[1], ' ', C.D[1], ' ', C.R[1].Items[2]);
  C.Free;
end;

// The third argument of Supports
procedure RunSupports;
var
  N: Integer;
  O: TThing;
  Keep: IThing;
  A: TThings;
  D: TArray<IThing>;
  C: TBox;
  S: string;
begin
  O := TThing.Create;
  Keep := O;
  A := Default(TThings);
  SetLength(D, 10);
  C := TBox.Create;
  N := 1;
  Show([N, Supports(O, IThing, A[Ord(TryStrToInt('5', N))]), N]);
  N := 1;
  Show([N, Supports(O, IThing, D[Ord(TryStrToInt('5', N))]), N]);
  N := 1;
  Show([N, Supports(O, IThing, C.T[Ord(TryStrToInt('5', N))]), N]);
  WriteLn(A[1] = Keep, ' ', D[1] = Keep, ' ', C.T[1] = Keep);
  // A string lent to the call beside it
  S := 'a' + IntToStr(1);
  ShowTexts(S, Ord(Supports(O, IThing, A[PutText(S, 'b' + IntToStr(2))])), S);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Ord(Supports(O, IThing, D[PutText(S, 'b' + IntToStr(2))])), S);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Ord(Supports(O, IThing, C.T[PutText(S, 'b' + IntToStr(2))])), S);
  WriteLn(A[5] = Keep, ' ', D[5] = Keep, ' ', C.T[5] = Keep);
  C.Free;
end;

// A var argument. A string read before it is lent to the call, which must not lose it
procedure RunVarArguments;
var
  N: Integer;
  S: string;
  A: TInts;
  D: TArray<Integer>;
  C: TBox;
begin
  A := Default(TInts);
  SetLength(D, 10);
  C := TBox.Create;
  SetLength(C.D, 10);
  N := 1;
  Show([N, Put(A[Put(N, 5)], 7), N]);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Put(A[PutText(S, 'b' + IntToStr(2))], 7), S);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Put(D[PutText(S, 'b' + IntToStr(2))], 7), S);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Put(C.F[PutText(S, 'b' + IntToStr(2))], 7), S);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Put(C.D[PutText(S, 'b' + IntToStr(2))], 7), S);
  S := 'a' + IntToStr(1);
  ShowTexts(S, Put(C.R[PutText(S, 'b' + IntToStr(2))].Items[2], 7), S);
  WriteLn(A[5], ' ', D[5], ' ', C.F[5], ' ', C.D[5], ' ', C.R[5].Items[2]);
  C.Free;
end;

// The variable that is appended to, and the one whose field is
procedure RunAppend;
var
  A: TInts;
  D: TArray<Integer>;
  B, C, Other: TBox;
begin
  A := Default(TInts);
  D := [1, 2, 3];
  D := D + [Put(A[PutArray(D)], 7)];
  WriteLn(Length(D), ' ', D[0], ' ', D[3]);
  B := TBox.Create;
  B.D := [1];
  Other := TBox.Create;
  Other.D := [8, 8];
  C := B;
  C.D := C.D + [Put(A[PutBox(C, Other)], 7)];
  WriteLn(Length(B.D), ' ', Length(Other.D), ' ', C = Other);
  B.Free;
  Other.Free;
end;

function MakeText(const Name: string): TText;
begin
  Result := function(N: Integer): string
  begin
    Result := Name + ' ' + IntToStr(N);
  end;
end;

function PutCallable(var X: TText): Integer;
begin
  X := MakeText('new' + IntToStr(1));
  Result := 5;
end;

// The value that is called
procedure RunCallable;
var
  F: TText;
  A: TInts;
begin
  A := Default(TInts);
  F := MakeText('old' + IntToStr(1));
  WriteLn(F(Put(A[PutCallable(F)], 7)));
  WriteLn(F(A[5]));
end;

// The values Assert records are those the condition read
procedure RunAssert;
var
  N: Integer;
  A: TInts;
begin
  A := Default(TInts);
  N := 1;
  try
    Assert(N = Put(A[Put(N, 5)], 7));
  except
    on E: EAssertionFailed do
      for var V in E.Values do
        WriteLn(V.Expr, ' = ', V.Value);
  end;
end;

begin
  RunTryStrToInt;
  RunSupports;
  RunVarArguments;
  RunAppend;
  RunCallable;
  RunAssert;
end.
