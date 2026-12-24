program TemplatesValues;

// The values a template reads (docs/spec/stdlib/Puy.Templates/README.md chapter 4): members of
// records and objects, dictionaries, lists, JSON, Nullable<T>, and what each is written as.

uses
  Puy.Templates, System.Classes, System.Generics.Collections, System.JSON, System.SysUtils;

type
  TLevel = (Low1, High1);
  TLevels = set of TLevel;

  TPoint = record
    X, Y: Integer;
    function ToString: string;
  end;

  TPerson = class
  private
    FName: string;
    FSecret: string;
    function GetTitle: string;
    procedure SetPin(const Value: string);
  public
    Age: Nullable<Integer>;
    Friend: TPerson;
    Where: TPoint;
    constructor Create(const AName: string);
    property Name: string read FName;
    property Title: string read GetTitle;
    // Can only be written
    property Pin: string write SetPin;
  end;

  TWorker = class(TPerson)
  public
    // Hides the one of the ancestor
    Name: Integer;
    function ToString: string; override;
  end;

  // A property over the field of the ancestor
  TTagged = class(TWorker)
  private
    function GetWhere: string;
  public
    property Where: string read GetWhere;
  end;

  // A list of the user's own: it has ToArray
  TDigits = class
  public
    function ToArray: TArray<Integer>;
  end;

function TPoint.ToString: string;
begin
  Result := IntToStr(X) + '/' + IntToStr(Y);
end;

constructor TPerson.Create(const AName: string);
begin
  FName := AName;
end;

function TPerson.GetTitle: string;
begin
  Result := 'Dr. ' + FName;
end;

procedure TPerson.SetPin(const Value: string);
begin
  FSecret := Value;
end;

function TWorker.ToString: string;
begin
  Result := 'worker';
end;

function TTagged.GetWhere: string;
begin
  Result := 'here';
end;

function TDigits.ToArray: TArray<Integer>;
begin
  Result := [7, 8];
end;

procedure Show(const Source: string; const Vars: array of const);
begin
  WriteLn(Source, ' => ', TTemplate.Parse(Source).Render(Vars));
end;

var
  Kind: TClass;
begin
  Kind := TPerson;
  var A := TPerson.Create('Ann');
  var B := TWorker.Create('Bob');
  B.Name := 5;
  A.Friend := B;
  A.Where.X := 3;
  A.Pin := '1234';
  Show('{{ a.name }} {{ a.NAME }} {{ a.title }} {{ a.where }} {{ a.where.x }} {{ a.friend }} ' +
      '{{ a.friend.title }} {{ a.friend.name }}', ['a', A]);
  // Private members, methods, properties that cannot be read, nil, no value: nothing
  Show('[{{ a.fname }}{{ a.gettitle }}{{ a.pin }}{{ a.friend.friend.name }}{{ a.age }}{{ a.0 }}]' +
      '{% if a.age is None %} no age{% endif %}', ['a', A]);
  B.Age := 30;
  var W := TTagged.Create('W');
  Show('{{ w.where }} {{ w.title }}', ['w', W]);
  W.Free;
  Show('{{ b.age }} {{ b.age|add:1 }}', ['b', B]);

  var L := TList<string>.Create(['p', 'q']);
  var O := TObjectList<TPerson>.Create;
  O.Add(A);
  var H := THashSet<Integer>.Create([4]);
  var S := TStringList.Create;
  S.Add('line');
  var G := TDigits.Create;
  Show('{{ l.1 }}[{{ l.2 }}] {{ l.count }} {{ l|length }} {{ o.0.name }} {{ h|join:"" }} ' +
      '{{ s.0 }} {{ s|length }} {{ g|join:"" }} {{ g|length }} {{ t.1.0 }}',
      ['l', L, 'o', O, 'h', H, 's', S, 'g', G, 't', 'x😀']);

  var D := TDictionary<string, Integer>.Create;
  D.Add('one', 1);
  D.Add('Count', 2);
  Show('{{ d.one }}[{{ d.ONE }}]{{ d.Count }}{{ d.count }} {{ d|length }} {{ d|join:"," }} ' +
      '{% for k, v in d.items %}{{ k }}={{ v }} {% endfor %}{{ d.keys|join:"," }} ' +
      '{{ d.values|join:"," }} {% for p in d.items %}{{ p.key }}{{ p.value }}{% endfor %} ' +
      '{% if "one" in d %}has{% endif %} {{ d|json_script }}', ['d', D]);
  var N := TObjectDictionary<Integer, TPerson>.Create;
  N.Add(5, A);
  var Bytes := TDictionary<Byte, string>.Create;
  Bytes.Add(5, 'five');
  Show('{{ n.5.name }}[{{ n.6 }}{{ n.x }}] {{ b.5 }}[{{ b.300 }}]', ['n', N, 'b', Bytes]);

  var J := TJSONValue.Parse('{"id":7,"big":12345678901234567890,"rate":1.50,"on":true,' +
      '"no":null,"tags":["a","b"],"in":{"k-v":1,"k":"<"},"items":3}');
  Show('{{ j.id }} {{ j.big }} {{ j.rate }} {{ j.on }} [{{ j.no }}] {{ j.tags.1 }} {{ j.in.k }} ' +
      '{{ j.items }} {{ j.tags|length }} {{ j.tags }} {{ j.in }} ' +
      '{% for k, v in j.in.items %}{{ k }}:{{ v }} {% endfor %}{{ j|length }} ' +
      '{% if j.id == 7 and "a" in j.tags %}ok{% endif %}', ['j', J]);

  var Set1: TLevels := [TLevel.High1];
  Show('{{ e }} {{ s }} {{ c }} {{ f }} {{ m }} {{ t }} {{ p }} {{ arr }} {{ i }}', ['e',
      TLevel.High1, 's', Set1, 'c', 'z', 'f', 2.0, 'm', Currency(1.10), 't', True, 'p', Kind,
      'arr', L.ToArray, 'i', -3]);

  // The variables given one by one, and an object as the variables
  var C := TTemplateContext.Create;
  C['a'] := 1;
  C.Add('p', A.Where);
  C['a'] := 2;
  WriteLn(TTemplate.Parse('{{ a }}{{ p.x }}[{{ A }}]').Render(C), C['a'].ToString,
      C['none'].IsEmpty);
  WriteLn(TTemplate.Parse('{{ Name }} {{ where.x }}').Render(A), ' ',
      TTemplate.Parse('{{ one }}').Render(D), ' ', TTemplate.Parse('{{ in.k }}').Render(J));
  C := TTemplateContext.FromObject(A);
  C['name'] := 'over';
  WriteLn(TTemplate.Parse('{{ name }} {{ title }}').Render(C));

  A.Free;
  B.Free;
  L.Free;
  O.OwnsObjects := False;
  O.Free;
  H.Free;
  S.Free;
  G.Free;
  D.Free;
  N.Free;
  Bytes.Free;
end.
