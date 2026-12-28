program YamlTypedDocuments;

// TYaml.SerializeAll<T> / DeserializeAll<T>: one value per document, the errors of all the
// documents with the index of each in the path, an empty document read as null, and the
// instances made before an error freed.
uses
  System.SysUtils, Puy.Serialization, Puy.Yaml;

type
  TManifest = record
    Kind: string;
    [YamlName('replica-count')]
    Replicas: Integer;
  end;

  TJob = class
  public
    Name: string;
    destructor Destroy; override;
  end;

destructor TJob.Destroy;
begin
  WriteLn('free ', Name);
  inherited;
end;

procedure ShowError(const Action: TProc);
begin
  try
    Action();
    WriteLn('no error');
  except
    on E: ESerializationError do
      for var Error in E.Errors do
        WriteLn(Error.ToString);
  end;
end;

begin
  var Manifests := TYaml.DeserializeAll<TManifest>(
    'Kind: Deployment'#10'replica-count: 3'#10'---'#10'Kind: Service'#10);
  for var M in Manifests do
    WriteLn(M.Kind, ' ', M.Replicas);
  Write(TYaml.SerializeAll<TManifest>(Manifests));

  WriteLn('-- none, and scalars');
  WriteLn('[', TYaml.SerializeAll<Integer>([]), ']');
  WriteLn(Length(TYaml.DeserializeAll<TManifest>('# nothing')));
  Write(TYaml.SerializeAll<Integer>([1, 2]));

  WriteLn('-- the words of YAML 1.1');
  WriteLn(TYaml.DeserializeAll<Boolean>('--- on'#10'--- off', TYamlVersion.yv11)[0]);

  WriteLn('-- an empty document');
  var Jobs := TYaml.DeserializeAll<TJob>('Name: a'#10'---'#10);
  WriteLn(Length(Jobs), ' ', Jobs[1] = nil);
  Jobs[0].Free;
  ShowError(procedure begin TYaml.DeserializeAll<TManifest>('Kind: a'#10'---'#10); end);

  WriteLn('-- errors');
  ShowError(procedure begin
    TYaml.DeserializeAll<TManifest>('Kind: 1'#10'---'#10'Kind: a'#10'replica-count: b'#10);
  end);
  ShowError(procedure begin TYaml.DeserializeAll<TJob>('Name: a'#10'---'#10'Name: 1'); end);
  ShowError(procedure begin TYaml.DeserializeAll<TJob>('Name: a'#10'---'#10'Name: "'); end);
  var Options := TSerialOptions.Default;
  Options.MaxErrors := 1;
  ShowError(procedure begin
    TYaml.DeserializeAll<TJob>('Name: a'#10'---'#10'Name: 1'#10'--- {}', Options);
  end);
  // The array of the documents is one level
  Options.MaxDepth := 1;
  ShowError(procedure begin TYaml.DeserializeAll<TManifest>('Kind: a', Options); end);
  ShowError(procedure begin TYaml.SerializeAll<TManifest>(Manifests, Options); end);
end.
