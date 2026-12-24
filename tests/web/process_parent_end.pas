program ProcessParentEnd;

// The children end with their parent, and theirs with them, without KillOnParentExit
// (docs/spec/web.md 4.12): the page has no other way to be rid of them.

uses Puy.Process, Puy.Tasks, System.SysUtils;

begin
  if ParamStr(1) = 'child' then
    TCommand.CreateSelf.Arg('grandchild').Spawn;
  if ParamStr(1) = 'grandchild' then
  begin
    WriteLn('all run');
    Flush(Output);
  end;
  if ParamCount > 0 then
  begin
    Sleep(60000);
    Exit;
  end;
  var Child := TCommand.CreateSelf.Arg('child').Stdout(TStdio.Pipe).Spawn;
  var Buffer: TBytes;
  SetLength(Buffer, 8);
  Child.Stdout.Read(Buffer, 0, 8);
  Write(TEncoding.UTF8.GetString(Buffer));
end.
