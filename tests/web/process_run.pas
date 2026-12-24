program ProcessRun;

// The children the page starts (docs/spec/web.md 4.12), each a run of this program: arguments, the
// environment, the standard streams joined every way, exit codes, and what the parent sees of itself.

uses
  Puy.OS,
  Puy.Platform,
  Puy.Process,
  Puy.Tasks,
  System.SysUtils;

procedure RunChild(const What: string);
begin
  if What = 'greet' then
  begin
    WriteLn('hello ', ParamStr(2), ', ', ParamCount, ' arguments, process ', GetProcessId);
    WriteLn('GREETING=', GetEnvironmentVariable('GREETING'));
    WriteLn(ErrOutput, 'and an error');
    ExitCode := 3;
  end
  else if What = 'upper' then
    while not Eof do
    begin
      var Line: string;
      ReadLn(Line);
      WriteLn(UpperCase(Line));
    end
  else if What = 'raise' then
    raise EConvertError.Create('the child failed')
  else if What = 'big' then
    // More than the pipes hold, on both streams
    for var I := 1 to 4000 do
    begin
      WriteLn(I, ' ', StringOfChar('o', 60));
      WriteLn(ErrOutput, I, ' ', StringOfChar('e', 60));
    end
  else if What = 'nested' then
    ExitCode := TCommand.CreateSelf.Args(['greet', 'grandchild']).Env('GREETING', 'deep').Status.Code + 1;
end;

function Child(const What: string): TCommand;
begin
  Result := TCommand.CreateSelf.Arg(What);
end;

begin
  if ParamCount > 0 then
  begin
    RunChild(ParamStr(1));
    Exit;
  end;
  WriteLn('process ', GetProcessId, ', can start: ', TCapabilities.Process, ', processors: ', GetProcessorCount >= 1);
  var Greeted := Child('greet').Arg('あ b').Env('GREETING', 'x=y').Output(False);
  Write(Greeted.StdoutText);
  WriteLn(Greeted.Status.ToString, ', error: ', Greeted.StderrText.Trim);
  Write(Child('upper').Input('one'#10'two 日本'#10).Output.StdoutText);
  var Failed := Child('raise').Output(False);
  WriteLn(Failed.Status.ToString, ', reported: ', Failed.StderrText.Contains('the child failed'));
  var Big := Child('big').Output;
  WriteLn('big: ', Length(Big.Stdout), ' and ', Length(Big.Stderr), ' bytes');
  // Both on one pipe
  var Both := Child('big').Stderr(TStdio.ToStdout).Output;
  WriteLn('both: ', Length(Both.Stdout), ' and ', Length(Both.Stderr), ' bytes');
  // The output of the parent, before the end of the child is seen
  WriteLn('inherited: ', Child('greet').Arg('all').Status.ToString);
  WriteLn(
    'one inherited: ',
    Child('greet').Arg('one').Stdout(TStdio.Null).Stderr(TStdio.ToStdout).Status.ToString
  );
  WriteLn('nested: ', Child('nested').Status.ToString);
  // A child that ends without reading its input
  var Ignored := Child('greet').Arg('x').Input(StringOfChar('i', 300000)).Output(False);
  WriteLn('ignored its input: ', Ignored.Status.ToString);
  // A wait given up does not lose the end
  var Waiter := Child('upper').Stdin(TStdio.Pipe).Spawn;
  var Status: TExitStatus;
  WriteLn('ended: ', Waiter.TryWait(Status), ', ', Status.ToString);
  try
    TTask.WithTimeout(
      20,
      procedure
      begin
        Waiter.Wait;
      end
    );
  except
    on E: ETimeoutError do
      WriteLn('still runs');
  end;
  Waiter.Stdin.Close;
  WriteLn(Waiter.Wait.ToString, ', ', Waiter.TryWait(Status), ', ', Waiter.Wait.ToString);
  try
    TCommand.Create('other').Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ': ', E.Message, ' ', E.ErrorKind = TIOErrorKind.ekNotFound);
  end;
end.
