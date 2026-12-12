program Main;

// The settings `puy run` read from `[runtime]` of puy.toml, with where each value came from.

uses
  Puy.Runtime;

const
  Sources: array[TRuntimeSettingSource] of string =
    ('default', 'config', 'environment', 'argument', 'api');

begin
  for var R in TRuntime.Snapshot.Settings do
    if (R.Name = 'log-format') or (R.Name = 'log-level') or (R.Name = 'log-time') or
      (R.Name = 'random-seed') or (R.Name = 'reap-orphans') or (R.Name = 'shutdown-grace') then
      WriteLn(R.Name, ' = ', R.Value, ' (', Sources[R.Source], ')');
end.
