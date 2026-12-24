program Main;

// `--variable-dump` shows the arguments and local variables of each frame in the report of an
// uncaught exception (docs/spec/exceptions.md 7.3); the settings say where it came from.

uses
  Puy.Runtime,
  System.SysUtils;

function Average(Total: Integer; const Items: TArray<Integer>): Integer;
begin
  Result := Total div Length(Items);
end;

begin
  for var S in TRuntime.Snapshot.Settings do
    if S.Name = 'variable-dump' then
      WriteLn(S.Value, ' ', S.Source = TRuntimeSettingSource.rsArgument);
  WriteLn(Average(10, []));
end.
