program CommandLineNotHoldable;

// E0798 for Puy.CommandLine (docs/spec/stdlib/Puy.Serialization/README.md 7.2, docs/spec/
// stdlib/Puy.CommandLine/README.md 4): the command line holds no nested record or class, no
// set and no dictionary.
uses System.Generics.Collections, Puy.CommandLine;

type
  TAddress = record
    Zip: string;
  end;

  TWithRecord = record
    Address: TAddress;
  end;

  TColor = (Red, Green);

  TWithSet = record
    Colors: set of TColor;
  end;

  TWithMap = class
  public
    Env: TDictionary<string, string>;
  end;

  TOther = class
  end;

  TWithClass = class
  public
    Other: TOther;
  end;

var
  R: TWithRecord;
  S: TWithSet;
  M: TWithMap;
  C: TWithClass;
begin
  R := TCommandLine.Parse<TWithRecord>;
  S := TCommandLine.Parse<TWithSet>;
  M := TCommandLine.Parse<TWithMap>;
  C := TCommandLine.Parse<TWithClass>;
end.
