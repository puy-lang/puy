program LoopVarReceiverErrors;

// What stays E0707 of the loop variable of an enclosing routine (semantics.md 4.9, objects.md
// 9.12): a method that may write `Self` called by a nested routine or by an anonymous method
// written before the loop (with a note on copying the variable), and a write in an anonymous
// method in the loop (an assignment, a property, a `var` argument)

type
  TCount = record
  private
    procedure SetTwice(Value: Integer);
  public
    N: Integer;
    function Show: Integer;
    property Field: Integer read N write N;
    property Twice: Integer read Show write SetTwice;
  end;

  TCountHelper = record helper for TCount
    function Helped: Integer;
  end;

  // Its own method may write `Self`, though the helper it extends is the standard library's
  TOwnHelper = record helper(TStringHelper) for string
    function Own: string;
  end;

procedure TCount.SetTwice(Value: Integer);
begin
  N := Value div 2;
end;

function TCount.Show: Integer;
begin
  Result := N;
end;

function TCountHelper.Helped: Integer;
begin
  Result := N;
end;

function TOwnHelper.Own: string;
begin
  Result := '<' + Self + '>';
end;

procedure Call(P: TProc);
begin
  P();
end;

procedure Change(var X: Integer);
begin
  X := 1;
end;

procedure Nested(const Items: TArray<TCount>);
var
  A, B, C, D: TCount;
  S: string;
  F: TProc;

  procedure ShowA;
  begin
    WriteLn(A.Show);
  end;

  procedure ShowB;
  begin
    WriteLn(B.Helped);
  end;

  procedure ShowC;
  begin
    WriteLn(C.Twice);
  end;

  procedure ShowS;
  begin
    WriteLn(S.ToUpper, S.Own);
  end;

begin
  for A in Items do
    ShowA;
  for B in Items do
    ShowB;
  for C in Items do
    ShowC;
  for S in ['a'] do
    ShowS;
  D := Default(TCount);
  F := procedure begin WriteLn(D.Show) end;
  for D in Items do
    F();
end;

procedure InLoop(const Items: TArray<TCount>);
begin
  for var R in Items do
    Call(procedure begin R.N := 1 end);
  for var R in Items do
    Call(procedure begin R.Field := 1 end);
  for var R in Items do
    Call(procedure begin R.Twice := 1 end);
  for var R in Items do
    Call(procedure begin Change(R.N) end);
  for var S in ['a'] do
    Call(procedure begin S := S.ToUpper end);
end;

begin
  Nested([]);
  InLoop([]);
end.
