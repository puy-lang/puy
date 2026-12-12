program AppSettings;

uses
  Puy.DotEnv,
  Puy.Serialization,
  Puy.Toml,
  System.SysUtils;

// Load application settings from TOML, let a .env file override a few of them,
// and report the mistyped values of a broken settings file.

type
  TServerSettings = record
    Host: string;
    Port: Integer;
    [TomlName('max-connections')]
    Connections: Integer;
  end;

  TDatabaseSettings = record
    Url: string;
    PoolSize: Integer;
    Replicas: TArray<string>;
  end;

  TSettings = record
    Name: string;
    Debug: Boolean;
    Features: TArray<string>;
    MaintenanceWindow: TDateTime;
    ReleasedAt: TInstant;
    Server: TServerSettings;
    Database: TDatabaseSettings;
  end;

  // Only the variables a deployment may override; APP_PORT maps to AppPort.
  TEnvOverrides = record
    AppPort: Integer;
    AppDebug: Boolean;
    AppFeatures: TArray<string>;
    DatabaseUrl: string;
  end;

const
  SettingsFile =
      '# Settings shipped with the application'#10 +
      'name = "order-desk"'#10 +
      'debug = false'#10 +
      'features = ["csv-import", "reports"]'#10 +
      'maintenance-window = 2026-01-04T02:30:00'#10 +
      'released-at = 2025-12-15T09:00:00+09:00'#10 +
      #10 +
      '[server]'#10 +
      'host = "0.0.0.0"'#10 +
      'port = 8080'#10 +
      'max-connections = 64'#10 +
      #10 +
      '[database]'#10 +
      'url = "postgres://localhost:5432/orders"'#10 +
      'pool-size = 4'#10 +
      'replicas = ["db-replica-1", "db-replica-2"]'#10;

  EnvFile =
      '# Overrides for the staging deployment'#10 +
      'APP_PORT=9090'#10 +
      'APP_DEBUG=true'#10 +
      'APP_FEATURES=csv-import, reports, audit-log'#10 +
      'DB_HOST=staging-db'#10 +
      'DATABASE_URL="postgres://${DB_HOST}:5432/orders"   # expanded from DB_HOST'#10;

  BrokenFile =
      'name = "order-desk"'#10 +
      'debug = "yes"'#10 +
      '[server]'#10 +
      'host = "0.0.0.0"'#10 +
      'port = "eighty"'#10;

function TomlOptions: TSerialOptions;
begin
  Result := TSerialOptions.Default;
  Result.Naming := TSerialNaming.snKebabCase;
end;

procedure ApplyOverrides(var Settings: TSettings; const EnvText: string);
begin
  var Options := TDotEnvOptions.Default;
  Options.Expand := True;
  var Env := TDotEnv.Parse(EnvText, Options);
  var Overrides := Env.Deserialize<TEnvOverrides>;
  if Env.ContainsKey('APP_PORT') then
    Settings.Server.Port := Overrides.AppPort;
  if Env.ContainsKey('APP_DEBUG') then
    Settings.Debug := Overrides.AppDebug;
  if Env.ContainsKey('APP_FEATURES') then
    Settings.Features := Overrides.AppFeatures;
  if Env.ContainsKey('DATABASE_URL') then
    Settings.Database.Url := Overrides.DatabaseUrl;
  WriteLn('Applied ', Env.Count, ' variables from .env: ', string.Join(', ', Env.Keys));
end;

procedure Show(const Settings: TSettings);
begin
  WriteLn('Settings for ', Settings.Name);
  WriteLn('  debug:        ', Settings.Debug);
  WriteLn('  features:     ', string.Join(', ', Settings.Features));
  WriteLn('  maintenance:  ', Settings.MaintenanceWindow.ToString);
  WriteLn('  released at:  ', Settings.ReleasedAt.ToString);
  WriteLn(
    '  listen on:    ',
    Settings.Server.Host,
    ':',
    Settings.Server.Port,
    ' (up to ',
    Settings.Server.Connections,
    ' connections)'
  );
  WriteLn('  database:     ', Settings.Database.Url, ', pool of ', Settings.Database.PoolSize);
  WriteLn('  replicas:     ', string.Join(', ', Settings.Database.Replicas));
end;

begin
  var Settings := TToml.Deserialize<TSettings>(SettingsFile, TomlOptions);
  ApplyOverrides(Settings, EnvFile);
  Show(Settings);

  // Every wrong value is reported with the path of the offending key.
  try
    TToml.Deserialize<TSettings>(BrokenFile, TomlOptions);
    WriteLn('The broken settings were accepted');
  except
    on E: ESerializationError do
    begin
      WriteLn('Rejected the broken settings (', Length(E.Errors), ' errors):');
      for var Error in E.Errors do
        WriteLn('  ', Error.Path, ': ', Error.Message);
    end;
  end;
end.
