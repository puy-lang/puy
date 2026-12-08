program SerialCodegenNotSerializable;

// E0796 (docs/spec/stdlib/Puy.Serialization/README.md 7.2): a member whose type cannot be
// written, found through the nested types and reported at the call that asks for the type, a
// class without a constructor to read it with, and a dictionary whose keys cannot be names.
uses System.SysUtils, System.Generics.Collections, Puy.Json, Puy.Serialization;

type
  TInner = record
    Callback: TProc;
  end;

  TFoo = record
    Inner: TInner;
  end;

  TSkipped = record
    [SerialIgnore] Callback: TProc;
    Name: string;
  end;

  TNoCtor = class
  public
    constructor Create(A: Integer);
  end;

  TByPoint = record
    Map: TDictionary<Double, string>;
  end;

constructor TNoCtor.Create(A: Integer);
begin
end;

var
  F: TFoo;
  K: TSkipped;
  P: TByPoint;
begin
  WriteLn(TJson.Serialize<TFoo>(F));
  WriteLn(TJson.Serialize<TSkipped>(K));
  TJson.Deserialize<TNoCtor>('{}');
  WriteLn(TJson.Serialize<TNoCtor>(nil));
  WriteLn(TJson.Serialize<TByPoint>(P));
  WriteLn(TJson.Serialize<TObject>(nil));
end.
