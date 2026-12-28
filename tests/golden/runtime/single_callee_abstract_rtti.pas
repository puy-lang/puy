program SingleCalleeAbstractRtti;

// An instance of an abstract class made through a class reference from its type information.
// The call through the base class must not run the only implementation
// (docs/design/inlining.md 3.13).

uses
  System.Rtti;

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
  var Info := TRttiContext.Create.GetType(TypeInfo(TSource)) as TRttiInstanceType;
  var C := TSourceClass(Info.MetaclassType);
  var S := C.Create;
  Show(S);
  S.Free;
  One.Free;
end.
