// puy-test: native-only, test-child
program ProcessDir;

// The child starts in the requested directory, which also resolves relative program paths.
uses
  System.Classes, System.SysUtils, Puy.Process;

procedure BadDir(const Dir: string);
begin
  try
    var Command := TCommand.Create('puy-test-child').Dir(Dir);
    Command.Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', StringReplace(E.Message, Dir, '<dir>', []));
  end;
end;

begin
  var Dir := GetEnvironmentVariable('PUY_TEST_CHILD_DIR');
  var FileName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(FileName).Dir(Dir).Arg('cwd').Stdout(TStdio.Pipe).Spawn;
  WriteLn(TStreamReader.Create(Child.Stdout).ReadLine = Dir);
  WriteLn(Child.Wait.Success);
  Child := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD_RELATIVE')).Dir(Dir).Spawn;
  WriteLn(Child.Wait.Success);
  BadDir(Dir + '-missing');
  BadDir(FileName);
end.
