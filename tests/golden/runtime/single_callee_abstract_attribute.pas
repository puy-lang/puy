program SingleCalleeAbstractAttribute;

// An instance of an abstract class made through a class reference that is the argument of an
// attribute. The call through the base class must not run the only implementation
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

  MakesAttribute = class(TCustomAttribute)
  public
    FClass: TSourceClass;
    constructor Create(AClass: TSourceClass);
  end;

  [Makes(TSource)]
  THolder = class
  end;

constructor MakesAttribute.Create(AClass: TSourceClass);
begin
  FClass := AClass;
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
  S.Free;
end;

begin
  Show(TOne.Create);
  var Info := TRttiContext.Create.GetType(TypeInfo(THolder));
  for var A in Info.GetAttributes do
    if A is MakesAttribute then
      Show(MakesAttribute(A).FClass.Create);
end.
