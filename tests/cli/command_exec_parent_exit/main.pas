program Main;

// The program that replaces a child of KillOnParentExit still ends with the parent, also as another
// user, a change that takes the request for it away.
uses
  Puy.OS, Puy.Process, Puy.Workers, System.Classes, System.SysUtils;

begin
  var Role := TAppWorker.Role;
  if Role = 'child' then
    TCommand.Create('/bin/sleep').Arg('60').UserId(1234, 1235).Exec
  else if Role = 'parent' then
  begin
    var Child := TCommand.CreateRole('child', []).KillOnParentExit.Spawn;
    WriteLn(Child.Pid);
    Flush(Output);
    Child.Wait;
  end
  else
  begin
    var Parent := TCommand.CreateRole('parent', []).Stdout(TStdio.Pipe).Spawn;
    var Line := TStreamReader.Create(Parent.Stdout).ReadLine;
    var Child := TProcesses.Open(StrToInt(Line));
    // `sleep` may be a link to a file of another name
    while Child.Name = TProcesses.Open(GetProcessId).Name do
      Sleep(10);
    WriteLn('replaced');
    Parent.Kill;
    Parent.Wait;
    Child.Wait;
    WriteLn('ended');
  end;
end.
