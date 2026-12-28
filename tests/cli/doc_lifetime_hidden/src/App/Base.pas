unit App.Base;

interface

type
  TBase = class(TRefObject)
  end;

  TPart = class(TRefObject)
  end;

  TProtected = class
  protected type
    TPart = class
    end;
  end;

  TWithPart = class
  public type
    TPart = class
    end;
  end;

  TPrivate = class(TWithPart)
  private type
    TPart = class(TRefObject)
    end;
  end;

implementation

end.
