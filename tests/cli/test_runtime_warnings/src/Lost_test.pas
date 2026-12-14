unit Lost_test;

interface

implementation

uses
  System.SysUtils, Puy.Tasks, Puy.Runtime;

// The exception of a task nobody reads is not warned of (W0030 is off), and the settings are
// those of `[runtime]`.
[Test]
procedure LosesAnException;
begin
  TTask.Detached(
    procedure
    begin
      raise EConvertError.Create('lost');
    end);
  TTask.Yield;
  for var R in TRuntime.Snapshot.Settings do
    if R.Name = 'long-host-operation' then
      Assert((R.Value = '2500') and (R.Source = TRuntimeSettingSource.rsConfig))
    else if R.Name = 'runtime-warnings' then
      Assert((R.Value = 'unretrieved-task-exception=off') and
        (R.Source = TRuntimeSettingSource.rsConfig));
end;

end.
