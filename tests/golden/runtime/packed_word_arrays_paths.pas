program PackedWordArraysPaths;

// Dynamic arrays held four bytes per element (types.md 9) where the VM reads and writes them
// itself: an element lent to a `var` parameter and touched through another path, dropped while
// lent, `TValue`, a frozen value, another isolate, a channel, and a JSON text.

uses
  System.SysUtils, System.Rtti, Puy.Isolates, Puy.Json, Puy.Tasks;

type
  TDoc = record
    Counts: TArray<Integer>;
    Sizes: TArray<Cardinal>;
    Ratios: TArray<Single>;
  end;

var
  A: TArray<Integer>;

procedure Touch(var X: Integer);
begin
  try
    A[1] := 9;
    WriteLn('written');
  except
    on E: EAliasError do
      WriteLn(E.Message);
  end;
  A[0] := -7;
  Inc(X);
end;

procedure Drop(var X: Integer);
begin
  SetLength(A, 1);
  X := 99;
end;

procedure Lending;
begin
  A := [1, -2, 3];
  Touch(A[1]);
  WriteLn(A[0], ' ', A[1], ' ', A[2]);
  try
    Drop(A[2]);
  except
    on E: ERangeError do
      WriteLn(E.Message);
  end;
  WriteLn(Length(A), ' ', A[0]);
end;

procedure Values;
begin
  var B: TArray<Cardinal> := [1, 4000000000];
  var V := TValue.From<TArray<Cardinal>>(B);
  WriteLn(V.GetArrayLength, ' ', V.GetArrayElement(1).AsInt64);
  V.SetArrayElement(0, TValue.From<Cardinal>(3000000000));
  WriteLn(B[0], ' ', V.ToString);
  var C: TArray<Single> := [0.5, -1.5];
  WriteLn(TValue.From<TArray<Single>>(C).GetArrayElement(1).AsExtended);
end;

procedure Crossing;
begin
  var B: TArray<Integer> := [Low(Integer), -1, High(Integer)];
  var C: TArray<Single> := [0.5, -1.5];
  var S := TShared<TArray<Integer>>.Create(B);
  WriteLn(Length(S.Value), ' ', S.Value[0], ' ', S.Value[2]);
  var Copied := S.Value;
  Copied[0] := 5;
  WriteLn(Copied[0], ' ', S.Value[0]);
  var F := TIsolate.Run<TArray<Cardinal>>(
    function: TArray<Cardinal>
    begin
      Result := [Cardinal(Length(B)), Cardinal(B[2]), Cardinal(Trunc(C[0] * 4)), High(Cardinal)];
    end
  );
  for var X in F.Value do
    Write(X, ' ');
  WriteLn;
  var Ch := TChannel<Integer>.Create(3);
  Ch.Send(-1);
  Ch.Send(High(Integer));
  Ch.Close;
  for var X in Ch do
    Write(X, ' ');
  WriteLn;
end;

procedure Json;
begin
  var D := TJson.Deserialize<TDoc>('{"Counts":[-1,2],"Sizes":[4294967295],"Ratios":[0.5,2]}');
  D.Counts := D.Counts + [3];
  WriteLn(TJson.Serialize<TDoc>(D));
end;

begin
  Lending;
  Values;
  Crossing;
  Json;
end.
