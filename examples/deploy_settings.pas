program DeploySettings;

uses
  Puy.Serialization,
  Puy.Testing,
  Puy.Yaml,
  System.Generics.Collections,
  System.IOUtils,
  System.SysUtils;

// Read the services to deploy from a YAML file, change one and write the file back, read a file
// of several documents, and report every mistake of a broken file at once.

type
  TRestart = (Never, OnFailure, Always);

  THealthCheck = record
    Path: string;
    [YamlName('interval-seconds')]
    Interval: Integer;
  end;

  TService = class
  public
    Image: string;
    Ports: TArray<string>;
    Environment: TDictionary<string, string>;
    Restart: TRestart;
    MemoryLimit: Nullable<Integer>;
    [SerialOmitDefault]
    HealthCheck: Nullable<THealthCheck>;
    destructor Destroy; override;
  end;

  TDeployment = class
  public
    [Required]
    Name: string;
    Services: TObjectDictionary<string, TService>;
    destructor Destroy; override;
  end;

  TRelease = record
    Version: string;
    ReleasedAt: TInstant;
    Notes: string;
  end;

const
  DeploymentFile = '''
      name: order-desk
      services:
        api: &service
          image: registry.example.com/order-desk:1.10
          ports: ["8080:80"]
          environment:
            LOG_LEVEL: info
            WORKERS: "4"          # a number for a string member needs its quotes
          restart: Always
          memory_limit: 512
          health_check:
            path: /healthz
            interval-seconds: 30
        worker:
          <<: *service            # everything of api but the members below
          ports: []
          memory_limit: null
          health_check: null
      ''';

  ReleasesFile = '''
      version: "1.10"
      released_at: 2026-12-01T09:00:00+09:00
      notes: |
        Faster imports.
        A new report.
      ---
      version: "1.9"
      released_at: 2026-10-15T09:00:00+09:00
      notes: Bug fixes
      ''';

  BrokenFile = '''
      services:
        api:
          image: 1.10
          ports: 8080
          restart: Sometimes
      ''';

destructor TService.Destroy;
begin
  Environment.Free;
  inherited;
end;

destructor TDeployment.Destroy;
begin
  Services.Free;
  inherited;
end;

function YamlOptions: TSerialOptions;
begin
  Result := TSerialOptions.Default;
  Result.Naming := TSerialNaming.snSnakeCase;
end;

procedure Show(Deployment: TDeployment);
begin
  WriteLn('Services of ', Deployment.Name);
  for var Service in Deployment.Services do
  begin
    Write('  ', Service.Key, ': ', Service.Value.Image);
    if Length(Service.Value.Ports) > 0 then
      Write(', ports ', string.Join(', ', Service.Value.Ports));
    if Service.Value.MemoryLimit.HasValue then
      Write(', ', Service.Value.MemoryLimit.Value, ' MB');
    if Service.Value.HealthCheck.HasValue then
      Write(', checked every ', Service.Value.HealthCheck.Value.Interval, ' s');
    WriteLn;
  end;
end;

procedure UpdateDeployment(const Path: string);
begin
  var Deployment := TYaml.Deserialize<TDeployment>(TFile.ReadAllText(Path), YamlOptions);
  try
    Show(Deployment);
    var Worker := Deployment.Services['worker'];
    Worker.Restart := TRestart.OnFailure;
    Worker.Environment['WORKERS'] := '8';
    TFile.WriteAllText(Path, TYaml.Serialize<TDeployment>(Deployment, YamlOptions));
  finally
    Deployment.Free;
  end;
  WriteLn;
  WriteLn('Written back:');
  Write(TFile.ReadAllText(Path));
end;

procedure ShowReleases(const Path: string);
begin
  WriteLn;
  WriteLn('Releases:');
  for var Release in TYaml.DeserializeAll<TRelease>(TFile.ReadAllText(Path), YamlOptions) do
    WriteLn(
      '  ',
      Release.Version,
      ' at ',
      Release.ReleasedAt.ToString,
      ': ',
      Release.Notes.Trim.Replace(#10, ' ')
    );
end;

procedure ShowMistakes(const Path: string);
begin
  WriteLn;
  try
    TYaml.Deserialize<TDeployment>(TFile.ReadAllText(Path), YamlOptions).Free;
    WriteLn('The broken file was accepted');
  except
    on E: ESerializationError do
    begin
      WriteLn('Rejected the broken file (', Length(E.Errors), ' errors):');
      for var Error in E.Errors do
        WriteLn('  ', Error.Path, ': ', Error.Message);
    end;
  end;
end;

begin
  // The files live in memory, so that the example leaves nothing behind.
  TFileSystem.Install(TMemoryFileSystem.Create('/deploy'));
  try
    TFile.WriteAllText('services.yaml', DeploymentFile);
    TFile.WriteAllText('releases.yaml', ReleasesFile);
    TFile.WriteAllText('broken.yaml', BrokenFile);
    UpdateDeployment('services.yaml');
    ShowReleases('releases.yaml');
    ShowMistakes('broken.yaml');
  finally
    TFileSystem.Uninstall;
  end;
end.
