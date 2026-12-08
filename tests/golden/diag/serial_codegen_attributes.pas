program SerialCodegenAttributes;

// E0797 where the attributes of Puy.Serialization are written (docs/spec/stdlib/
// Puy.Serialization/README.md 7.4), whether a type is converted or not: the places they cannot
// be applied to, their arguments, the classes of [SerialSubtypes], the type names they share.
uses Puy.Serialization;

type
  TColor = (Red, Green);

  TBase = class
  public
    [SerialSubtypes(TBase)] F: Integer;
    [SerialAsOrdinal] S: string;
    [SerialAsOrdinal] C: TColor;
    [SerialName('')] G: Integer;
  end;

  TChild = class;
  TOther = class
  end;

  [SerialSubtypes(TChild, TOther)]
  TShape = class
  end;

  TChild = class(TShape)
  end;

  TTwiceChild = class;

  [SerialSubtypes(TTwiceChild, TTwiceChild)]
  TTwice = class
  end;

  TTwiceChild = class(TTwice)
  end;

  TLeft = class;
  TRight = class;

  [SerialSubtypes(TLeft, TRight)]
  TSameName = class
  end;

  TLeft = class(TSameName)
  end;

  [SerialTypeName('TSameName')]
  TRight = class(TSameName)
  end;

  [SerialTypeKey('k')]
  TKeyed = class
  private
    FX: Integer;
  public
    [Required] property X: Integer read FX;
  end;

  [SerialSubtypes(TChild)]
  TRecord = record
    [DenyUnknownKeys] A: Integer;
  end;

[SerialIgnore]
procedure P;
begin
end;

begin
end.
