program RttiAttributeDefaultArgs;

// The instance GetAttributes makes (docs/spec/rtti.md 5.8, docs/spec/attributes.md 4.2) gets
// the defaults of the parameters the attribute leaves out, class references and others alike.
uses System.Rtti;

type
  ListAttribute = class(TCustomAttribute)
  private
    FFirst, FSecond, FThird: TClass;
    FCount: Integer;
    FName: string;
  public
    constructor Create(First: TClass; Second: TClass = nil; Third: TClass = nil;
      Count: Integer = 7; const Name: string = 'none');
  end;

  [List(TObject)]
  TOne = class
  end;

  [List(TObject, TOne, nil, 2)]
  TTwo = class
  end;

constructor ListAttribute.Create(First, Second, Third: TClass; Count: Integer;
  const Name: string);
begin
  FFirst := First;
  FSecond := Second;
  FThird := Third;
  FCount := Count;
  FName := Name;
end;

procedure Show(C: TClass);
var
  Ctx: TRttiContext;
begin
  Ctx := TRttiContext.Create;
  for var A in Ctx.GetType(C).GetAttributes do
  begin
    var L := ListAttribute(A);
    Write(C.ClassName, ': ', L.FFirst.ClassName, ' ', Assigned(L.FSecond), ' ',
      Assigned(L.FThird), ' ', L.FCount, ' ', L.FName);
    if Assigned(L.FSecond) then
      Write(' ', L.FSecond.ClassName);
    WriteLn;
  end;
end;

begin
  Show(TOne);
  Show(TTwo);
end.
