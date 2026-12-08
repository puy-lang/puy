program SerialPathsContainers;

// The two paths of the typed conversion (docs/spec/stdlib/Puy.Serialization/README.md 9) give
// the same writer calls and the same JSON for the arrays, containers, records and JSON values
// of the table (8.1), and read the same text into the same values (a container made again, an
// existing one cleared); ToJSONValue<T> / FromJSONValue<T> go through a DOM with the same result
// as the text (docs/spec/stdlib/Puy.Json/README.md 1, 2.3, 3).
uses System.SysUtils, System.Rtti, System.JSON, System.JSON.Readers, System.Generics.Collections,
  Puy.Json, Puy.Serialization;

type
  TColor = (Red, Green, Blue);

  TPoint = record
    X, Y: Integer;
  end;

  TItem = class
  public
    Name: string;
    constructor Create; overload;
    constructor Create(const AName: string); overload;
  end;

  TArrays = class
  public
    Fixed: array[1..3] of Integer;
    Grid: array[0..1, 0..1] of Byte;
    Numbers: TArray<Integer>;
    Points: TArray<TPoint>;
    Nested: TArray<TArray<string>>;
    Empty: TArray<Double>;
    Items: TArray<TItem>;
    destructor Destroy; override;
  end;

  TContainers = class
  public
    List: TList<Integer>;
    Objects: TObjectList<TItem>;
    Tags: THashSet<string>;
    Ages: TDictionary<string, Integer>;
    ById: TDictionary<Integer, string>;
    ByColor: TDictionary<TColor, TPoint>;
    Owned: TObjectDictionary<string, TItem>;
    Missing: TList<string>;
    destructor Destroy; override;
  end;

  TShape = record
    Origin: TPoint;
    Corners: array[0..1] of TPoint;
    Caption: string;
  end;

  TDocument = class
  public
    Title: string;
    Extra: TJSONValue;
    Meta: TJSONObject;
    Rows: TJSONArray;
    Nothing: TJSONValue;
  end;

constructor TItem.Create;
begin
  inherited Create;
end;

constructor TItem.Create(const AName: string);
begin
  inherited Create;
  Name := AName;
end;

destructor TArrays.Destroy;
begin
  for var I in Items do
    I.Free;
  inherited;
end;

destructor TContainers.Destroy;
begin
  List.Free;
  Objects.Free;
  Tags.Free;
  Ages.Free;
  ById.Free;
  ByColor.Free;
  Owned.Free;
  Missing.Free;
  inherited;
end;

const
  Shapes = [TSerialShape.ssNested, TSerialShape.ssArray, TSerialShape.ssMap,
    TSerialShape.ssNull, TSerialShape.ssJsonValue];

procedure Compare<T: class>(const Name: string; const V: T; ShowCalls: Boolean = False);
begin
  var Generated := TSerialRecorder.Create;
  SerialWrite<T>(Generated, V, Shapes);
  var Rtti := TSerialRecorder.Create;
  TSerialRtti.Write(Rtti, TValue.From<TObject>(V));
  var J1 := TJson.Serialize<T>(V);
  var J2 := TJson.SerializeObject(V);
  // The DOM holds the same digits as the text
  var J3 := TJson.ToJSONValue<T>(V).ToJSON;
  if (Generated.ToString = Rtti.ToString) and (J1 = J2) and (J1 = J3) then
    WriteLn(Name, ': same ', J1)
  else
  begin
    WriteLn(Name, ': DIFFERENT');
    Write(Generated.ToString, '--', sLineBreak, Rtti.ToString);
    WriteLn(J1);
    WriteLn(J2);
    WriteLn(J3);
  end;
  if ShowCalls then
    Write(Rtti.ToString);
end;

function Outcome<T: class, NotRefCounted>(const S: string; C: TClass; Path: Integer): string;
begin
  try
    var V: T;
    case Path of
      0: V := TJson.Deserialize<T>(S);
      1: V := TJson.DeserializeObject(S, C) as T;
    else
      V := TJson.FromJSONValue<T>(TJSONValue.Parse(S));
    end;
    Result := TJson.Serialize<T>(V);
    V.Free;
  except
    on E: ESerializationError do
    begin
      Result := E.Message;
      for var X in E.Errors do
        Result := Result + sLineBreak + '  ' + X.ToString;
    end;
  end;
end;

// Reads S through the generated code, through RTTI and from a DOM: the same values or errors.
procedure CompareRead<T: class, NotRefCounted>(const Name, S: string; C: TClass);
begin
  var A := Outcome<T>(S, C, 0);
  var B := Outcome<T>(S, C, 1);
  var D := Outcome<T>(S, C, 2);
  if (A = B) and (A = D) then
    WriteLn(Name, ' read: same ', A)
  else
    WriteLn(Name, ' read: DIFFERENT', sLineBreak, A, sLineBreak, B, sLineBreak, D);
end;

begin
  var Arrays := TArrays.Create;
  Arrays.Fixed[1] := 1;
  Arrays.Fixed[3] := 3;
  Arrays.Grid[1, 0] := 9;
  Arrays.Numbers := [5, 6];
  Arrays.Points := [Default(TPoint), Default(TPoint)];
  Arrays.Points[1].X := 2;
  Arrays.Nested := [['a'], [], ['b', 'c']];
  Arrays.Items := [TItem.Create('one'), nil];
  Compare<TArrays>('arrays', Arrays, True);
  CompareRead<TArrays>('arrays', TJson.Serialize<TArrays>(Arrays), TArrays);
  CompareRead<TArrays>('arrays', '{"Fixed": [1, 2], "Grid": [[1], [2, 3, 4]], ' +
    '"Numbers": [1, "x", 3], "Points": [{"X": 1, "Z": 2}], "Items": [{"Name": 5}]}', TArrays);
  Arrays.Free;

  var Boxes := TContainers.Create;
  Boxes.List := TList<Integer>.Create([3, 1, 2]);
  Boxes.Objects := TObjectList<TItem>.Create;
  Boxes.Objects.Add(TItem.Create('a'));
  Boxes.Tags := THashSet<string>.Create(['x']);
  Boxes.Ages := TDictionary<string, Integer>.Create;
  Boxes.Ages.Add('ann', 30);
  Boxes.Ages.Add('bob', 41);
  Boxes.ById := TDictionary<Integer, string>.Create;
  Boxes.ById.Add(-7, 'seven');
  Boxes.ByColor := TDictionary<TColor, TPoint>.Create;
  Boxes.ByColor.Add(TColor.Green, Default(TPoint));
  Boxes.Owned := TObjectDictionary<string, TItem>.Create([TDictionaryOwnership.doOwnsValues]);
  Boxes.Owned.Add('k', TItem.Create('v'));
  Compare<TContainers>('containers', Boxes);
  CompareRead<TContainers>('containers', TJson.Serialize<TContainers>(Boxes), TContainers);
  CompareRead<TContainers>('containers', '{"List": [1, "x"], "ById": {"1.5": "a", "2": "b"}, ' +
    '"ByColor": {"Purple": {}, "Red": {"X": 1}}, "Owned": {"k": null}, "Missing": null}',
    TContainers);
  Boxes.Free;

  var Shape := Default(TShape);
  Shape.Origin.X := 1;
  Shape.Corners[1].Y := 4;
  Shape.Caption := 'box';
  var Recorder := TSerialRecorder.Create;
  TSerialRtti.Write(Recorder, TValue.From<TShape>(Shape));
  var Generated := TSerialRecorder.Create;
  SerialWrite<TShape>(Generated, Shape, Shapes);
  WriteLn('record: ', Recorder.ToString = Generated.ToString);
  var Context := TRttiContext.Create;
  var Back := TSerialRtti.Read(TJsonSerialReader.Create(
    TJsonTextReader.Create(TJson.Serialize<TShape>(Shape)), TSerialOptions.Default),
    Context.GetType(TypeInfo(TShape)));
  WriteLn('record read: ', TJson.Serialize<TShape>(Back.AsType<TShape>));

  var Doc := TJson.Deserialize<TDocument>(
    '{"Title": "t", "Extra": [1, 2.50, {"a": null}], "Meta": {"k": true}, "Rows": [], ' +
    '"Nothing": null}');
  Compare<TDocument>('JSON values', Doc);
  CompareRead<TDocument>('JSON values', TJson.Serialize<TDocument>(Doc), TDocument);
  CompareRead<TDocument>('JSON values', '{"Meta": [1], "Rows": {}, "Extra": 1e2}', TDocument);
  Doc.Free;

  // A DOM written and read at the top level
  WriteLn(TJson.ToJSONValue<TArray<Integer>>([1, 2]).ToJSON, ' ',
    TJson.ToJSONValue<Nullable<Integer>>(Default(Nullable<Integer>)).ToJSON, ' ',
    TJson.ToJSONValue<string>('s').ToJSON);
  WriteLn(Length(TJson.FromJSONValue<TArray<Integer>>(TJSONValue.Parse('[1, 2, 3]'))), ' ',
    TJson.FromJSONValue<Nullable<Integer>>(nil).HasValue);
end.
