program Main;

// The runtime warnings follow `runtime-warnings` and `long-host-operation` of `[runtime]` below
// the environment variables (docs/spec/tasks.md 10.0): the exception of a task that nobody reads
// is warned of (W0030) only when the setting leaves the warning on.

uses
  System.SysUtils, Puy.Tasks, Puy.Runtime;

const
  Sources: array[TRuntimeSettingSource] of string =
    ('default', 'config', 'environment', 'argument', 'api');

begin
  for var R in TRuntime.Snapshot.Settings do
    if (R.Name = 'long-host-operation') or (R.Name = 'runtime-warnings') then
      WriteLn(R.Name, ' = ', R.Value, ' (', Sources[R.Source], ')');
  TTask.Detached(
    procedure
    begin
      raise EConvertError.Create('lost');
    end);
  TTask.Yield;
  WriteLn('done');
end.
