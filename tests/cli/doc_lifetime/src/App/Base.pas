unit App.Base;

interface

type
  TBase = class(TRefObject)
  end;

  TBaseAlias = TBase;

  TBox = class
  end;

  TBox<T> = class(TRefObject)
  end;

  TItem = class
  end;

  TOuter = class
  public type
    TInner = class(TRefObject)
    end;
  end;

implementation

end.
