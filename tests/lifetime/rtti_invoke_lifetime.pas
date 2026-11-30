// puy-test: memory-limit=1m
program RttiInvokeLifetime;

// Invoking methods and making attributes through System.Rtti counts what goes in and out like
// the calls written in the code (rtti.md 5.7, 5.8): the arguments, the result, the var
// arguments written back and the method values made for each call are let go of (the loop would
// run out of the 1 MB limit if anything were kept); instances of a reference counted class
// passed in and returned are destroyed by the end of the routine that invoked (rtti.md 3.8);
// the attributes' instances live until the isolate ends.

uses System.SysUtils, System.Rtti;

type
  TItem = class(TRefObject)
  public
    Tag: string;
    destructor Destroy; override;
  end;

  TMarkAttribute = class(TCustomAttribute)
  public
    destructor Destroy; override;
  end;

  [TMark]
  TWorker = class
  public
    function Join(const A, B: string): string;
    procedure Append(var S: string; var Xs: TArray<string>);
    function Pick(A, B: TItem): TItem;
    function Make(const Tag: string): TItem;
  end;

var
  Destroyed: Integer;

destructor TItem.Destroy;
begin
  Inc(Destroyed);
  inherited;
end;

destructor TMarkAttribute.Destroy;
begin
  WriteLn('attribute destroyed');
  inherited;
end;

function TWorker.Join(const A, B: string): string;
begin
  Result := A + B;
end;

procedure TWorker.Append(var S: string; var Xs: TArray<string>);
begin
  S := S + '!';
  Xs := Xs + [S];
end;

function TWorker.Pick(A, B: TItem): TItem;
begin
  if A.Tag < B.Tag then
    Result := A
  else
    Result := B;
end;

function TWorker.Make(const Tag: string): TItem;
begin
  Result := TItem.Create;
  Result.Tag := Tag;
end;

procedure InvokeRefCounted(T: TRttiType; W: TWorker);
begin
  for var I := 1 to 3000 do
  begin
    var A := TItem.Create;
    A.Tag := 'a';
    var V := T.GetMethod('Pick').Invoke(W, [A, T.GetMethod('Make').Invoke(W, ['b'])]);
    if V.AsType<TItem> <> A then
      WriteLn('bad pick');
    V := T.GetMethod('Make').Invoke(W, [StringOfChar('c', 100)]);
    if Length(V.AsType<TItem>.Tag) <> 100 then
      WriteLn('bad make');
  end;
  WriteLn('destroyed in the routine ', Destroyed);
end;

var
  Ctx: TRttiContext;
  T: TRttiType;
  W: TWorker;
  A: TArray<TValue>;
begin
  Ctx := TRttiContext.Create;
  T := Ctx.GetType(TWorker);
  W := TWorker.Create;
  for var I := 1 to 3000 do
  begin
    var S := T.GetMethod('Join').Invoke(W, [StringOfChar('a', 200), 'b']).AsString;
    if Length(S) <> 201 then
      WriteLn('bad join');
    if Length(T.GetAttributes) <> 1 then
      WriteLn('bad attributes');
    SetLength(A, 2);
    A[0] := StringOfChar('c', 100);
    A[1] := TValue.From<TArray<string>>([StringOfChar('d', 100)]);
    T.GetMethod('Append').Invoke(W, A);
    var Xs := A[1].AsType<TArray<string>>;
    if Length(Xs) <> 2 then
      WriteLn('bad append');
  end;
  InvokeRefCounted(T, W);
  WriteLn('destroyed ', Destroyed);
  var Last := A[1].AsType<TArray<string>>;
  WriteLn(Length(A[0].AsString), ' ', Length(Last[1]));
  A := nil;
  W.Free;
  WriteLn('end');
end.
