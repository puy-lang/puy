unit App.Shapes;

interface

uses
  App.Broken, App.Missing;

type
  TFromBroken = class(TBase)
  end;

  TFromMissing = class(App.Missing.TBase)
  end;

  TGrandchild = class(TFromBroken)
  end;

  TCircle = class(TCircle.TPart)
  end;

  // The names of the compiler are known all the same
  TPlain = class(TObject)
  end;

  EShape = class(Exception);

  TNested = class(TFromBroken)
  type
    TPart = class(TObject)
    end;
  end;

implementation

end.
