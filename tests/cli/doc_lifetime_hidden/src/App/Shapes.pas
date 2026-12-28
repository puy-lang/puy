unit App.Shapes;

interface

uses
  App.Base;

type
  // The `TBase` of `App.Base`: that of this unit is declared later
  TEarly = class(TBase)
  end;

type
  TBase = class
  end;

  // The one above
  TLate = class(TBase)
  end;

  TOuter = class
  strict private type
    TPart = class
    end;
  public type
    // The one above
    TNear = class(TPart)
    end;
    TMiddle = class
    type
      // The `TPart` of `App.Base`: that of `TOuter` is only seen in `TOuter` itself
      TFar = class(TPart)
      end;
    end;
  end;

  TOther = class(TProtected)
  public type
    TMiddle = class
    type
      // The `TPart` of `App.Base`: that of `TProtected` is not seen here
      TFar = class(TPart)
      end;
    end;
  end;

  // The `TPart` of `TWithPart`: that of `TPrivate` is not seen in this unit
  TQualified = class(TPrivate.TPart)
  end;

implementation

end.
