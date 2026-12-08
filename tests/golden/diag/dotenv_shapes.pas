program DotEnvShapes;

// E0798: a .env member cannot hold a nested object, a dictionary, or a Nullable<T>.
uses System.Generics.Collections, Puy.DotEnv;

type
  TAddress = record
    Zip: string;
  end;

  TWithAddress = record
    Address: TAddress;
  end;

  TWithMap = record
    Values: TDictionary<string, string>;
  end;

  TWithNullable = record
    Count: Nullable<Integer>;
  end;

begin
  var Env := TDotEnv.Create;
  Env.Deserialize<TWithAddress>;
  Env.Deserialize<TWithMap>;
  Env.Deserialize<TWithNullable>;
end.
