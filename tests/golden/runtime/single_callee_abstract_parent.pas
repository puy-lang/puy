program SingleCalleeAbstractParent;

// An instance of an abstract class made through the parent of its implementation.
// The call through the base class must not run the only implementation
// (docs/design/inlining.md 3.13).

type
  TSource = class abstract
  public
    function Next: Integer; virtual; abstract;
  end;
  TSourceClass = class of TSource;

  TOne = class(TSource)
  public
    function Next: Integer; override;
  end;

function TOne.Next: Integer;
begin
  Result := 1;
end;

procedure Show(S: TSource);
begin
  try
    WriteLn(S.Next);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var One: TSource := TOne.Create;
  Show(One);
  var C := TSourceClass(One.ClassType.ClassParent);
  var S := C.Create;
  Show(S);
  S.Free;
  One.Free;
end.
