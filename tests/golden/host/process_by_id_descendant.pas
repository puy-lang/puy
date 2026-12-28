// puy-test: native-only, test-child
program ProcessByIdDescendant;

// A process that this program did not start is stopped and waited for by its ID.
uses
  System.Classes, System.SysUtils, Puy.Process;

begin
  // The child writes the ID of its own child, and ends
  var Child := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD'))
    .Arg('spawn_id=sleep=60000').Stdout(TStdio.Pipe).Spawn;
  var Id := StrToInt64(TStreamReader.Create(Child.Stdout).ReadLine);
  WriteLn(Child.Wait.Success);
  var Process := TProcesses.Open(Id);
  WriteLn(Process.Pid <> Child.Pid, ' ', Process.IsRunning);
  WriteLn(ChangeFileExt(Process.Name, ''));
  Process.Kill;
  Process.Wait;
  WriteLn(Process.IsRunning);
  WriteLn(TProcesses.TryOpen(Id, Process.StartId, Process));
end.
