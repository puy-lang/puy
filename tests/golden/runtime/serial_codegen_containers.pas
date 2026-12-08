program SerialCodegenContainers;

// The arrays, the lists, the sets and the dictionaries (docs/spec/stdlib/Puy.Serialization/
// README.md 8.1), and the properties of a class read through their accessors: written, read
// back into new instances (8.4), and written again the same.
uses System.SysUtils, System.Generics.Collections, Puy.Json, Puy.Serialization;

type
  TKind = (Alpha, Beta);
  TItem = class
  public
    Name: string;
  end;
  TGrid = array[0..1, 1..2] of Integer;

  TBox = class
  private
    FWidth: Integer;
    FLabel: string;
    function GetArea: Integer;
    procedure SetLabel(const V: string);
  public
    Names: TList<string>;
    Items: TObjectList<TItem>;
    Tags: THashSet<Integer>;
    Counts: TDictionary<string, Integer>;
    ByKind: TDictionary<TKind, Double>;
    ById: TObjectDictionary<Integer, TItem>;
    Grid: TGrid;
    Rows: TArray<TArray<Integer>>;
    Child: TItem;
    constructor Create;
    destructor Destroy; override;
    property Width: Integer read FWidth write FWidth;
    property Area: Integer read GetArea;
    property Caption: string read FLabel write SetLabel;
  end;

function TBox.GetArea: Integer;
begin
  Result := FWidth * FWidth;
end;

procedure TBox.SetLabel(const V: string);
begin
  FLabel := '[' + V + ']';
end;

constructor TBox.Create;
begin
  Names := TList<string>.Create;
  Items := TObjectList<TItem>.Create;
end;

destructor TBox.Destroy;
begin
  Names.Free;
  Items.Free;
  Tags.Free;
  Counts.Free;
  ByKind.Free;
  ById.Free;
  Child.Free;
  inherited;
end;

var
  B: TBox;
  It: TItem;
begin
  B := TBox.Create;
  B.Names.Add('a');
  B.Names.Add('b');
  It := TItem.Create;
  It.Name := 'one';
  B.Items.Add(It);
  B.Tags := THashSet<Integer>.Create;
  B.Tags.Add(3);
  B.Counts := TDictionary<string, Integer>.Create;
  B.Counts.Add('x', 1);
  B.Counts.Add('y', 2);
  B.ByKind := TDictionary<TKind, Double>.Create;
  B.ByKind.Add(TKind.Beta, 2.5);
  B.ById := TObjectDictionary<Integer, TItem>.Create([TDictionaryOwnership.doOwnsValues]);
  It := TItem.Create;
  It.Name := 'ten';
  B.ById.Add(10, It);
  B.Grid[1, 2] := 9;
  B.Rows := [[1, 2], [], [3]];
  B.Width := 3;
  B.Caption := 'L';
  var S := TJson.Serialize<TBox>(B);
  WriteLn(S);
  B.Free;
  // Read-only properties are skipped; the setter runs on the value read
  B := TJson.Deserialize<TBox>(S);
  WriteLn(TJson.Serialize<TBox>(B));
  WriteLn(B.Names.Count, ' ', B.Items[0].Name, ' ', B.ById[10].Name, ' ', B.Caption);
  B.Free;

  // A top-level list and dictionary; nil is null
  var L := TJson.Deserialize<TList<Integer>>('[5, 6]');
  WriteLn(TJson.Serialize<TList<Integer>>(L), ' ', TJson.Serialize<TList<Integer>>(nil));
  L.Free;

  // Integer keys: -0 is 0, and UInt64 keys keep their upper half
  var D := TJson.Deserialize<TDictionary<Int64, Integer>>('{"-0": 1, "-9223372036854775808": 2}');
  WriteLn(TJson.Serialize<TDictionary<Int64, Integer>>(D));
  D.Free;
  var DU := TJson.Deserialize<TDictionary<UInt64, Integer>>('{"18446744073709551615": 1, "-0": 2}');
  WriteLn(TJson.Serialize<TDictionary<UInt64, Integer>>(DU));
  DU.Free;
  try
    TJson.Deserialize<TDictionary<UInt64, Integer>>('{"-1": 1}').Free;
  except
    on E: ESerializationError do WriteLn(E.Message);
  end;

  // A key that does not convert, a static array of the wrong length
  try
    TJson.Deserialize<TDictionary<Integer, string>>('{"1": "a", "x": "b"}').Free;
  except
    on E: ESerializationError do WriteLn(E.Message);
  end;
  try
    TJson.Deserialize<TGrid>('[[1, 2], [3]]');
  except
    on E: ESerializationError do WriteLn(E.Message);
  end;
end.
