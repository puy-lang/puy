program DestructorInOperand;

// An operand, index or value that calls nothing can still run a destructor: `as` writes over the
// interface the last time round the loop made. What was read before it is not changed by what the
// destructor writes (semantics.md 3.1, types.md 9.1, objects.md 2.6; M7-147). Each loop here
// frees an instance from the second time round on.

uses System.SysUtils, Puy.Isolates;

type
  INamed = interface
    ['{6F1B2C4E-0D3A-4B7F-9C11-223344556677}']
  end;
  TOnFree = reference to procedure;
  TCounted = class(TInterfacedObject, INamed)
    destructor Destroy; override;
  end;
  TBox = class(TInterfacedObject, INamed)
    S: string;
    N: Integer;
    Next: TBox;
    destructor Destroy; override;
  end;
  TPair = record
    S: string;
  end;
  TPlain = class
    N: Integer;
  end;
  TSub = class(TPlain)
  end;

var
  OnFree: TOnFree;
  S: string;
  U: UTF8String;
  R: TPair;
  L: TArray<string>;
  B: TBox;
  A: TArray<TArray<Integer>>;
  F: TShared<TArray<TArray<Integer>>>;
  P: TPlain;

destructor TCounted.Destroy;
begin
  if Assigned(OnFree) then
    OnFree();
  inherited;
end;

destructor TBox.Destroy;
begin
  WriteLn('free ', S, ' ', N);
  inherited;
end;

function NewBox(const S: string): TBox;
begin
  Result := TBox.Create;
  Result.S := S;
end;

// `T := T + X` appends to the T read before X: a global, a UTF8String, a field, an element
procedure Appends;
begin
  S := 'a';
  OnFree := procedure begin S := S + 'D'; end;
  for var I := 1 to 3 do
    S := S + Chr(66 + Ord((TCounted.Create as INamed) = nil));
  WriteLn(S);
  U := 'a';
  OnFree := procedure begin U := U + UTF8String('D'); end;
  for var I := 1 to 3 do
    U := U + Chr(66 + Ord((TCounted.Create as INamed) = nil));
  WriteLn(U);
  R.S := 'a';
  OnFree := procedure begin R.S := R.S + 'D'; end;
  for var I := 1 to 3 do
    R.S := R.S + Chr(66 + Ord((TCounted.Create as INamed) = nil));
  WriteLn(R.S);
  L := ['a'];
  OnFree := procedure begin L := ['new']; end;
  for var I := 1 to 3 do
    L[0] := L[0] + Chr(66 + Ord((TCounted.Create as INamed) = nil));
  WriteLn(L[0]);
end;

// `Supports` lets go of the old value of its third argument
procedure SupportsArgument;
begin
  OnFree := procedure begin S := 'changed'; end;
  var Source: INamed := TCounted.Create;
  var Old: INamed := TCounted.Create;
  S := 'a';
  S := S + Chr(65 + Ord(Supports(Source, INamed, Old)));
  WriteLn(S);
end;

// `Supports` with a GUID and a cast copy their operand, a local variable too: the copy of the
// last time round is let go of (a failed cast leaves one)
procedure CopiedOperands;
begin
  OnFree := procedure begin S := S + 'D'; end;
  var Id: TGUID := INamed;
  S := 'a';
  for var I := 1 to 3 do
  begin
    var X: INamed := TCounted.Create;
    S := S + Chr(65 + Ord(Supports(X, Id)));
    X := nil;
  end;
  WriteLn(S);
  P := TPlain.Create;
  var O: TObject := TCounted.Create;
  for var I := 1 to 2 do
  begin
    S := 'a';
    try
      S := S + Chr(66 + (O as TPlain).N);
    except
      on EInvalidCast do
        O := P;
    end;
    WriteLn(S);
  end;
  FreeAndNil(P);
end;

// The instance is the one read before the value, though B holds another by then
procedure InstanceFields;
begin
  OnFree := procedure begin B := NewBox('new'); end;
  B := NewBox('one');
  for var I := 1 to 2 do
    B.S := B.S + Chr(66 + Ord((TCounted.Create as INamed) = nil));
  WriteLn(B.S);
  B := NewBox('two');
  for var I := 1 to 2 do
    B.N := I * 10 + Ord((TCounted.Create as INamed) = nil);
  WriteLn(B.S, ' ', B.N);
end;

// A string, a nested array and a frozen value read before their index
procedure Indices;
begin
  OnFree := procedure begin S := 'z' + IntToStr(Length(S)); end;
  for var I := 1 to 3 do
  begin
    S := 'abc' + IntToStr(I);
    Write(S[4 + Ord((TCounted.Create as INamed) = nil)], ' ');
  end;
  WriteLn;
  OnFree := procedure begin A := [[7, 7], [8, 8]]; end;
  for var I := 1 to 3 do
  begin
    A := [[1, 2], [I, 4]];
    Write(A[1][Ord((TCounted.Create as INamed) = nil)], ' ');
  end;
  WriteLn;
end;

procedure SetFrozen(N: Integer);
begin
  F := TShared<TArray<TArray<Integer>>>.Create([[1, 2], [N, 4]]);
end;

procedure FrozenIndex;
begin
  OnFree := procedure begin SetFrozen(70); end;
  for var I := 1 to 3 do
  begin
    SetFrozen(I);
    Write(F.Value[1][Ord((TCounted.Create as INamed) = nil)], ' ');
  end;
  WriteLn;
end;

procedure Show(const Values: array of const);
begin
  WriteLn(Values[0].IsType<TSub>, ' ', Values[1].AsType<Integer>);
end;

// The class of an instance in an `array of const` is read before a later element frees it
procedure OpenArray;
begin
  OnFree := procedure begin FreeAndNil(P); end;
  for var I := 1 to 3 do
  begin
    if P = nil then
      P := TSub.Create;
    var O: TObject := P;
    Show([O, Ord((TCounted.Create as INamed) = nil)]);
  end;
  FreeAndNil(P);
end;

procedure ShowName(const Values: array of const);
begin
  WriteLn((Values[0].AsType<INamed> as TBox).S, ' ', Values[1].AsType<Integer>);
end;

// A local variable in an `array of const` is read before `Supports` in a later element writes it
procedure WrittenLater;
begin
  OnFree := nil;
  var Source: INamed := NewBox('source');
  var Old: INamed := NewBox('old');
  ShowName([Old, Ord(Supports(Source, INamed, Old))]);
  WriteLn((Old as TBox).S);
end;

// What is read before such an operand is not held past its statement: each instance is freed
// where the program lets go of it, not when the routine ends
procedure NotHeld;
begin
  OnFree := nil;
  B := NewBox('first');
  var Other := NewBox('second');
  var Boxes: TArray<TBox> := [Other];
  B.Next := Boxes[Length(Boxes) - 1];
  B := nil;
  WriteLn('after B');
  Boxes := [NewBox('third'), nil];
  WriteLn(Boxes[Ord((TCounted.Create as INamed) = nil)].S);
  Boxes := nil;
  WriteLn('after Boxes ', Length(Boxes));
  B := NewBox('fourth');
  Show([B, Ord((TCounted.Create as INamed) = nil)]);
  B := nil;
  WriteLn('end');
end;

// A value made by a call stays to the end of the routine, whatever runs after it
procedure MadeValue;
begin
  NewBox('made').N := 5 + Ord(B = nil);
  WriteLn('end');
end;

begin
  Appends;
  SupportsArgument;
  CopiedOperands;
  InstanceFields;
  Indices;
  FrozenIndex;
  OpenArray;
  WrittenLater;
  NotHeld;
  MadeValue;
end.
