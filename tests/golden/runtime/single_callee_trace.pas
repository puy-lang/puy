program SingleCalleeTrace;

// The stack trace of an exception in a virtual method no class overrides, inlined into its
// caller, names the method and the lines of both (docs/design/inlining.md 3.13).

type
  TRatio = class(TRefObject)
  private
    FBottom: Integer;
  public
    function Of100: Integer; virtual;
  end;

function TRatio.Of100: Integer;
begin
  Result := 100 div FBottom;
end;

function Twice(R: TRatio): Integer;
begin
  Result := 2 *
    R.Of100;
end;

begin
  var R := TRatio.Create;
  WriteLn(Twice(R));
end.
