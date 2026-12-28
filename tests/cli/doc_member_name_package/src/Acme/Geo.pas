unit Acme.Geo;

interface

type
  TOuter = class
  private
    type
      THidden = class
        procedure Frobnicate;
      end;
  public
    type
      TInner = class
        // Overloads are named once
        procedure Frobnicate; overload;
        procedure Frobnicate(N: Integer); overload;
      end;
  end;

  TOther = class
  private
    procedure Frobnicate;
  end;

  // A helper of the package is named by its own name
  TAcmeHelper = record helper for Double
    procedure Frobnicate;
  end;

implementation

procedure TOuter.THidden.Frobnicate;
begin
end;

procedure TOuter.TInner.Frobnicate;
begin
end;

procedure TOuter.TInner.Frobnicate(N: Integer);
begin
end;

procedure TOther.Frobnicate;
begin
end;

procedure TAcmeHelper.Frobnicate;
begin
end;

end.
