program SerialPathsDifferences;

// The two differences between the paths of the typed conversion
// (docs/spec/stdlib/Puy.Serialization/README.md 9): TJson.SerializeObject writes the top-level
// instance as its actual class, and what the generated code refuses at compile time (a type that
// cannot be written, a class without a constructor to read it with, two members with one key)
// is an ESerializationError at run time.
uses System.SysUtils, System.JSON, Puy.Json, Puy.Serialization;

type
  TAnimal = class
  public
    Name: string;
  end;

  TDog = class(TAnimal)
  public
    Barks: Boolean;
  end;

  TPen = class
  public
    Animal: TAnimal;
    destructor Destroy; override;
  end;

  THandler = class
  public
    Name: string;
    Callback: TProc;
  end;

  TNoDefault = class
  public
    Value: Integer;
    constructor Create(AValue: Integer);
  end;

  THolder = class
  public
    Item: TNoDefault;
    Count: Integer;
  end;

  // Its nearest class declaring Create has no public one without parameters: the generated
  // code refuses it (E0796), the path through RTTI reports it (not the ancestor's Create)
  THidden = class
  private
    constructor Create;
  public
    Value: Integer;
  end;

  THiddenHolder = class
  public
    Item: THidden;
  end;

  TWithJson = class
  public
    J: TJSONValue;
  end;

  TTwice = class
  public
    [SerialName('Id')] Key: Integer;
    Id: Integer;
  end;

destructor TPen.Destroy;
begin
  Animal.Free;
  inherited;
end;

constructor THidden.Create;
begin
  inherited Create;
end;

constructor TNoDefault.Create(AValue: Integer);
begin
  inherited Create;
  Value := AValue;
end;

procedure Show(const E: ESerializationError);
begin
  WriteLn(E.Message);
  for var X in E.Errors do
    WriteLn('  ', X.ToString, ' [', X.Kind, ']');
end;

begin
  // TSerialRtti writes a TJSONValue member before any entry of Puy.Json is called (it does not
  // depend on what the program called first)
  var WithJson := TWithJson.Create;
  WithJson.J := TJSONNumber.Create(1);
  var Calls := TSerialRecorder.Create;
  TSerialRtti.Write(Calls, TValue.From<TObject>(WithJson));
  Write(Calls.ToString);
  WithJson.Free;

  var Dog := TDog.Create;
  Dog.Name := 'rex';
  Dog.Barks := True;
  // The top-level instance as its actual class; the generated code for the static class refuses
  // a class it does not list
  WriteLn(TJson.SerializeObject(Dog));
  WriteLn(TJson.SerializeObject(Dog) = TJson.Serialize<TDog>(Dog));
  try
    WriteLn(TJson.Serialize<TAnimal>(Dog));
  except
    on E: ESerializationError do Show(E);
  end;
  // A nested instance follows the rules of the generated code on both paths
  var Pen := TPen.Create;
  Pen.Animal := Dog;
  try
    WriteLn(TJson.SerializeObject(Pen));
  except
    on E: ESerializationError do Show(E);
  end;
  try
    WriteLn(TJson.Serialize<TPen>(Pen));
  except
    on E: ESerializationError do Show(E);
  end;
  Pen.Free;

  // A member that cannot be written
  var H := THandler.Create;
  H.Name := 'h';
  try
    WriteLn(TJson.SerializeObject(H));
  except
    on E: ESerializationError do Show(E);
  end;
  H.Free;
  try
    TJson.DeserializeObject('{"Name": "n", "Callback": 1}', THandler).Free;
  except
    on E: ESerializationError do Show(E);
  end;

  // A class without a constructor to read it with
  try
    TJson.DeserializeObject('{"Count": 1, "Item": {"Value": 2}}', THolder).Free;
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.DeserializeObject('{}', TNoDefault).Free;
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.DeserializeObject('{"Item": {"Value": 1}}', THiddenHolder).Free;
  except
    on E: ESerializationError do Show(E);
  end;
  var Holder := THolder.Create;
  WriteLn(TJson.SerializeObject(Holder));
  Holder.Free;

  // Two members with one key
  var Twice := TTwice.Create;
  try
    WriteLn(TJson.SerializeObject(Twice));
  except
    on E: ESerializationError do Show(E);
  end;
  Twice.Free;
  try
    TJson.DeserializeObject('{"Id": 1}', TTwice).Free;
  except
    on E: ESerializationError do Show(E);
  end;
end.
