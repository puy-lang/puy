program SerialCodegenClasses;

// Classes (docs/spec/stdlib/Puy.Serialization/README.md 8.3, 8.4): the type key of
// [SerialSubtypes], the classes chosen when read, the errors of the classes not listed, the
// instance a member already holds read into, and the instances freed when the reading fails.
uses System.SysUtils, Puy.Json, Puy.Serialization;

type
  TCircle = class;
  TSquare = class;

  [SerialSubtypes(TCircle, TSquare)]
  [SerialTypeKey('kind')]
  TShape = class abstract(TRefObject)
  public
    Name: string;
  end;

  [SerialTypeName('circle')]
  TCircle = class(TShape)
  public
    Radius: Double;
  end;

  TSquare = class(TShape)
  public
    Side: Integer;
  end;

  TTriangle = class(TShape)
  end;

  TOptions = class
  public
    Level: Integer;
    Tag: string;
    constructor Create;
  end;

  TConfig = class
  public
    Options: TOptions;
    Shapes: TArray<TShape>;
    constructor Create;
    destructor Destroy; override;
  end;

constructor TOptions.Create;
begin
  Level := 1;
  Tag := 'default';
end;

constructor TConfig.Create;
begin
  Options := TOptions.Create;
end;

destructor TConfig.Destroy;
begin
  Options.Free;
  inherited;
end;

procedure Show(const E: ESerializationError);
begin
  WriteLn(E.Message);
  for var X in E.Errors do
    WriteLn('  ', X.ToString);
end;

var
  C: TConfig;
  Circle: TCircle;
  Square: TSquare;
begin
  Circle := TCircle.Create;
  Circle.Name := 'c';
  Circle.Radius := 2;
  Square := TSquare.Create;
  Square.Side := 4;
  C := TConfig.Create;
  C.Shapes := [Circle, Square, nil];
  var S := TJson.Serialize<TConfig>(C);
  WriteLn(S);
  C.Free;

  // The classes chosen by the type key, wherever it is in the object
  C := TJson.Deserialize<TConfig>(
    '{"Shapes": [{"Side": 5, "kind": "TSquare"}, {"kind": "circle", "Radius": 1}]}');
  WriteLn(C.Shapes[0].ClassName, ' ', C.Shapes[1].ClassName, ' ', TJson.Serialize<TConfig>(C));
  // The instance the constructor made is read into: the keys it lacks keep their values
  WriteLn(C.Options.Level, ' ', C.Options.Tag);
  C.Free;
  C := TJson.Deserialize<TConfig>('{"Options": {"Level": 3}}');
  WriteLn(C.Options.Level, ' ', C.Options.Tag);
  C.Free;
  C := TJson.Deserialize<TConfig>('{"Options": null}');
  WriteLn(C.Options = nil);
  C.Free;

  try
    TJson.Serialize<TShape>(TTriangle.Create);
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.Deserialize<TShape>('{"kind": "hexagon"}');
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.Deserialize<TShape>('{"Name": "q"}');
  except
    on E: ESerializationError do Show(E);
  end;
  // The instances made before the error are freed: no leak is reported
  try
    TJson.Deserialize<TConfig>('{"Options": {"Level": "x"}}');
  except
    on E: ESerializationError do Show(E);
  end;
end.
