program SingleCalleeAbstractSelf;

// An instance of an abstract class made through the `Self` of a class method called on it.
// The call through the base class must not run the only implementation
// (docs/design/inlining.md 3.13).

type
  TSource = class abstract
  public
    function Next: Integer; virtual; abstract;
    class function Make: TSource;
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

class function TSource.Make: TSource;
begin
  var C: TSourceClass := Self;
  Result := C.Create;
end;

procedure Show(S: TSource);
begin
  try
    WriteLn(S.Next);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  S.Free;
end;

begin
  Show(TOne.Make);
  Show(TSource.Make);
end.
