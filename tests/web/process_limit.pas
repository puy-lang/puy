program ProcessLimit;

// The limit of the processes of the tree (2 here), counted over children and grandchildren; the
// page sees the processes and signals one (docs/spec/web.md 4.12).

uses Puy.Process, Puy.Signals, Puy.Tasks, System.SysUtils;

begin
  if ParamStr(1) = 'child' then
  begin
    var Grandchild := TCommand.CreateSelf.Args(['grandchild', '日本']).Stdout(TStdio.Null).Spawn;
    WriteLn('started ', Grandchild.Pid);
    Flush(Output);
    // Ends with it
    Halt(Ord(Grandchild.Wait.Signal));
  end;
  if ParamStr(1) = 'grandchild' then
  begin
    Sleep(60000);
    Exit;
  end;
  var Child := TCommand.CreateSelf.Arg('child').Stdout(TStdio.Pipe).Spawn;
  var Buffer: TBytes;
  SetLength(Buffer, 10);
  Child.Stdout.Read(Buffer, 0, 10);
  Write(TEncoding.UTF8.GetString(Buffer));
  try
    TCommand.CreateSelf.Arg('grandchild').Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('two run');
  WriteLn('child: ', Child.Wait.ToString);
  // There is room again
  var Next := TCommand.CreateSelf.Arg('grandchild').Spawn;
  WriteLn('next ', Next.Pid);
end.
