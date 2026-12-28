program AnonLoopVarReceiver;

// A method called on the loop variable of the enclosing routine in an anonymous method gets a
// copy, as in the body of the loop itself (objects.md chapter 6): what it writes to `Self` does
// not reach the loop variable, local or global. A write of a global one does (semantics.md 4.5).

type
  TCount = record
  private
    FN: Integer;
    function GetTwice: Integer;
    procedure SetN(Value: Integer);
  public
    Name: string;
    procedure Bump;
    function Show: string;
    property N: Integer read FN write SetN;
    property Field: Integer read FN write FN;
    property Twice: Integer read GetTwice;
  end;

  TBox = record
    Inner: TCount;
    Items: array[0..1] of TCount;
  end;

function TCount.GetTwice: Integer;
begin
  Result := FN * 2;
end;

procedure TCount.SetN(Value: Integer);
begin
  FN := Value;
end;

procedure TCount.Bump;
begin
  FN := FN + 1;
  Name := Name + '!';
end;

function TCount.Show: string;
begin
  Result := Name + '=' + FN.ToString;
end;

procedure Call(P: TProc);
begin
  P();
end;

function Make(const Name: string; N: Integer): TCount;
begin
  Result := Default(TCount);
  Result.Name := Name;
  Result.N := N;
end;

procedure Locals;
var
  C: TCount;
  B: TBox;
begin
  // The helpers of the standard library, for each kind of loop
  for var S in ['ab', 'cde'] do
    Call(procedure begin WriteLn(S.ToUpper, S.Length) end);
  for var I := 9 to 10 do
    Call(procedure begin WriteLn(I.ToString.PadLeft(3)) end);
  // `Bump` writes a copy; so do the methods called through a field and an element
  for var R in [Make('r', 1)] do
  begin
    Call(procedure begin R.Bump; WriteLn(R.Show, ' ', R.Twice) end);
    WriteLn(R.Show);
  end;
  for C in [Make('c', 1), Make('d', 2)] do
  begin
    Call(procedure begin C.Bump; WriteLn(C.Show) end);
    WriteLn(C.Show);
  end;
  B := Default(TBox);
  B.Inner := Make('i', 3);
  B.Items[1] := Make('e', 4);
  for var X in [B] do
    Call(
      procedure
      begin
        X.Inner.Bump;
        X.Items[1].Bump;
        WriteLn(X.Inner.Show, ' ', X.Items[1].Show);
      end);
  // An anonymous method, and a nested routine, in an anonymous method in the loop
  for var R in [Make('n', 5)] do
    Call(
      procedure
        procedure Inner;
        begin
          R.Bump;
          WriteLn(R.Show);
        end;
      begin
        Inner;
        Call(procedure begin R.Bump; WriteLn(R.Show) end);
      end);
end;

var
  G: TCount;

begin
  Locals;
  for G in [Make('g', 1), Make('h', 2)] do
  begin
    Call(procedure begin G.Bump; WriteLn(G.Show, ' ', G.Twice) end);
    WriteLn(G.Show);
    // Writes, not calls: they reach the global variable
    Call(procedure begin G.N := 10 end);
    WriteLn(G.Show);
    Call(procedure begin G.Field := 20; G.Name := 'w' end);
    WriteLn(G.Show);
  end;
  // Outside a loop the method writes the variable
  Call(procedure begin G.Bump end);
  WriteLn(G.Show);
end.
