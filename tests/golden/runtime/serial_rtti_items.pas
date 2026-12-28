// The conversion through RTTI reads the elements of the containers without TRttiMethod.Invoke
// (docs/spec/rtti.md 7.6): every container, wherever it is, by the ToArray of the actual class.
program SerialRttiItems;

uses
  Puy.Json,
  System.Generics.Collections,
  System.Rtti;

type
  TItem = class
    N: Integer;
    constructor Create(AN: Integer);
  end;

  // An instance of a descendant in a member of the container's type
  TNumbers = class(TList<Integer>)
  public
    function Total: Integer;
  end;

  TPoint = record
    X, Y: Integer;
  end;

  TAll = class
  public
    Empty: TList<Integer>;
    None: TList<Integer>;
    Sub: TList<Integer>;
    Points: TList<TPoint>;
    Items: TObjectList<TItem>;
    One: THashSet<string>;
    Counts: TDictionary<string, Integer>;
    ById: TObjectDictionary<Integer, TItem>;
    Nested: TDictionary<string, TList<TArray<Integer>>>;
    Several: TArray<TList<string>>;
    destructor Destroy; override;
  end;

constructor TItem.Create(AN: Integer);
begin
  N := AN;
end;

function TNumbers.Total: Integer;
begin
  Result := 0;
  for var I in Self do
    Result := Result + I;
end;

destructor TAll.Destroy;
begin
  Empty.Free;
  Sub.Free;
  Points.Free;
  Items.Free;
  One.Free;
  Counts.Free;
  ById.Free;
  for var L in Nested.Values do
    L.Free;
  Nested.Free;
  for var L in Several do
    L.Free;
  inherited;
end;

function Point(X, Y: Integer): TPoint;
begin
  Result := Default(TPoint);
  Result.X := X;
  Result.Y := Y;
end;

begin
  var A := TAll.Create;
  try
    A.Empty := TList<Integer>.Create;
    var Sub := TNumbers.Create;
    Sub.AddRange([1, 2, 3]);
    A.Sub := Sub;
    A.Points := TList<TPoint>.Create;
    A.Points.Add(Point(1, 2));
    A.Items := TObjectList<TItem>.Create;
    A.Items.Add(TItem.Create(7));
    A.One := THashSet<string>.Create;
    A.One.Add('one');
    A.Counts := TDictionary<string, Integer>.Create;
    A.Counts.Add('a', 1);
    A.ById := TObjectDictionary<Integer, TItem>.Create([TDictionaryOwnership.doOwnsValues]);
    A.ById.Add(5, TItem.Create(8));
    A.Nested := TDictionary<string, TList<TArray<Integer>>>.Create;
    A.Nested.Add('n', TList<TArray<Integer>>.Create);
    A.Nested['n'].Add([1, 2]);
    A.Several := [TList<string>.Create, TList<string>.Create];
    A.Several[1].Add('x');
    WriteLn(TJson.SerializeObject(A));
    // The container itself
    WriteLn(TJson.SerializeObject(A.Counts));
    WriteLn(TJson.SerializeObject(A.Items));
    // The program's own Invoke still finds every method
    var Context := TRttiContext.Create;
    WriteLn(Context.GetType(TNumbers).GetMethod('Total').Invoke(Sub, []).AsInteger);
    WriteLn(Context.GetType(TNumbers).GetMethod('Contains').Invoke(Sub, [2]).AsBoolean);
  finally
    A.Free;
  end;
end.
