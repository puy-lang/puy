program RuntimeSnapshotSettings;

// The settings `puy run` read, with where each value came from (environment variables in
// runtime_snapshot_settings.env, an argument, defaults), in TRuntime.Snapshot and SnapshotJson
// (docs/spec/stdlib/Puy.Runtime/README.md 5): a value the program changes through the API is
// then the one in effect, with the source rsApi.

uses
  System.SysUtils, Puy.Runtime, Puy.Signals;

const
  Sources: array[TRuntimeSettingSource] of string =
    ('default', 'config', 'environment', 'argument', 'api');

procedure Show;
begin
  var S := TRuntime.Snapshot;
  for var R in S.Settings do
    if (R.Name = 'log-level') or (R.Name = 'random-seed') or (R.Name = 'shutdown-grace') or
      (R.Name = 'stdout-buffering') then
      WriteLn(R.Name, ' = ', R.Value, ' (', Sources[R.Source], ')');
  WriteLn('logging: ', S.Logging.Level, ' ', S.Logging.Format, ' ', S.Logging.Output);
end;

begin
  Show;
  WriteLn(TRuntime.SnapshotJson.Contains(
    '{"name":"shutdown-grace","value":"250","source":"environment"}'));
  TSignals.ShutdownGrace := 500;
  Show;
  WriteLn(TRuntime.SnapshotJson.Contains('{"name":"shutdown-grace","value":"500","source":"api"}'));
end.
