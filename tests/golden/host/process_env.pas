// puy-test: native-only, test-child
program ProcessEnv;

// The child sees the isolate's environment followed by the builder's ordered changes.
uses
  System.Classes, System.SysUtils, Puy.OS, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Command := TCommand.Create(ProgramName).Stdout(TStdio.Pipe)
    .Args(['env=ADDED', 'env=PUY_TEST_HOME', 'env=ISOLATE']);
  Command.Env('ADDED', 'first').Env('ADDED', 'second').EnvRemove('PUY_TEST_HOME');
  SetEnvironmentVariable('ISOLATE', 'from isolate');
  var Child := Command.Spawn;
  Write(TStreamReader.Create(Child.Stdout).ReadToEnd);
  WriteLn(Child.Wait.Success);

  Child := TCommand.Create(ProgramName).Stdout(TStdio.Pipe)
    .Args(['env=PUY_TEST_HOME', 'env=BEFORE', 'env=AFTER'])
    .Env('BEFORE', 'old').EnvClear.Env('AFTER', 'new').Spawn;
  Write(TStreamReader.Create(Child.Stdout).ReadToEnd);
  WriteLn(Child.Wait.Success);
end.
