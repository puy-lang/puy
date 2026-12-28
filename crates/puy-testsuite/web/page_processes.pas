program PageProcesses;

// The child processes of a page of `puy build --target web` that need a page to be checked
// (browser.mjs; docs/spec/web.md 4.13). The first argument says what to do; without one, it shows
// how a page that starts none says so.

uses
  Puy.Crypto,
  Puy.IO.Pipes,
  Puy.Net.HttpClient,
  Puy.Platform,
  Puy.Process,
  Puy.Tasks,
  System.SysUtils;

procedure Start(const Name: string);
begin
  WriteLn(Name, ': ', TCommand.Create(Name).Status.ToString);
end;

procedure Programs;
begin
  Start('hello');
  Start('small');
  try
    Start('missing');
  except
    on E: Exception do
      WriteLn('missing: ', E.ClassName, ': ', E.Message);
  end;
  // Its diagnostic depends on the file
  WriteLn('page: ', TCommand.Create('page').Stderr(TStdio.Null).Status.ToString);
  try
    TCommand.Create('hello').Dir('/tmp').Spawn;
  except
    on E: Exception do
      WriteLn('directory: ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('nested: ', TCommand.CreateSelf.Arg('hello').Status.ToString);
end;

procedure Limit;
begin
  var Children: TArray<TChildProcess> := nil;
  try
    while True do
      Children := Children + [TCommand.CreateSelf.Arg('sleep').Spawn];
  except
    on E: EInOutError do
    begin
      WriteLn(Length(Children), ' started');
      WriteLn(E.Message);
    end;
  end;
  for var Child in Children do
    Child.Kill;
  for var Child in Children do
    Child.Wait;
  WriteLn('all killed');
  WriteLn(TCommand.CreateSelf.Arg('seven').Status.ToString);
end;

// The child writes a line, connects to a named pipe (standard error and ReadLn would write its
// output out), and ends when the parent closes the connection.
procedure Buffering;
begin
  var Listener := TNamedPipeListener.Listen('page-processes');
  // With `line`, a line that goes to a pipe is there while the child runs
  var Child := TCommand.CreateSelf.Arg('say').Env('PUY_STDOUT_BUFFERING', 'line')
    .Stdout(TStdio.Pipe).Spawn;
  var Connection := Listener.Accept;
  try
    TTask.WithTimeout(
      10000,
      procedure
      begin
        var Buffer: TBytes;
        SetLength(Buffer, 100);
        var Count := Child.Stdout.Read(Buffer, 0, Length(Buffer));
        Write('line: ', TEncoding.UTF8.GetString(Buffer, 0, Count));
      end
    );
  except
    on ETimeoutError do
      WriteLn('line: nothing came');
  end;
  Connection.Close;
  Child.Wait;

  // With `full`, what goes where the parent writes waits for the end of the child
  Child := TCommand.CreateSelf.Arg('say').Env('PUY_STDOUT_BUFFERING', 'full').Spawn;
  Connection := Listener.Accept;
  Sleep(100);
  WriteLn('full: the child wrote');
  Connection.Close;
  Child.Wait;
  Listener.Close;
end;

procedure Say;
begin
  WriteLn('from the child');
  var Connection := TNamedPipe.Connect('page-processes');
  var Buffer: TBytes;
  SetLength(Buffer, 1);
  Connection.Read(Buffer, 0, 1);
end;

// Asks for /ping until it is stopped.
procedure Ping(const Base, Name: string);
begin
  var Client := THTTPClient.Create;
  var Count := 0;
  while True do
  begin
    Client.Get(Base + '/ping?' + Name + IntToStr(Count));
    Inc(Count);
    if Count = 1 then
    begin
      WriteLn('+');
      Flush(Output);
    end;
    Sleep(20);
  end;
end;

procedure Leave(const Base: string);
begin
  var Child := TCommand.CreateSelf.Args(['child', Base]).Stdout(TStdio.Pipe).Spawn;
  // One line of each
  var Buffer: TBytes;
  SetLength(Buffer, 4);
  var Got := 0;
  while Got < 4 do
    Inc(Got, Child.Stdout.Read(Buffer, Got, 4 - Got));
  WriteLn('both run');
end;

begin
  var What := ParamStr(1);
  if What = 'programs' then
    Programs
  else if What = 'hello' then
    Start('hello')
  else if What = 'limit' then
    Limit
  else if What = 'sleep' then
    Sleep(60000)
  else if What = 'seven' then
    ExitCode := 7
  else if What = 'fatal' then
  begin
    var Said := TCommand.CreateSelf.Arg('allocate').Output(False);
    WriteLn(Said.Status.ToString);
    Write(Said.StderrText);
  end
  else if What = 'allocate' then
    TCryptoRandom.Bytes(100000000)
  else if What = 'stuck' then
  begin
    // Nobody reads its output, and it ends all the same
    var Child := TCommand.CreateSelf.Arg('fill').Stdout(TStdio.Pipe).Stderr(TStdio.Null).Spawn;
    WriteLn(Child.Wait.ToString);
  end
  else if What = 'fill' then
  begin
    TTask.Detached(
      procedure
      begin
        Sleep(100);
        TCryptoRandom.Bytes(100000000);
      end
    );
    WriteLn(StringOfChar('x', 300000));
  end
  else if What = 'buffering' then
    Buffering
  else if What = 'say' then
    Say
  else if What = 'leave' then
    Leave(ParamStr(2))
  else if What = 'child' then
  begin
    TCommand.CreateSelf.Args(['grandchild', ParamStr(2)]).Spawn;
    Ping(ParamStr(2), 'child');
  end
  else if What = 'grandchild' then
    Ping(ParamStr(2), 'grandchild')
  else
  begin
    WriteLn('can start: ', TCapabilities.Process);
    try
      TCommand.Create('hello').Spawn;
    except
      on E: ENotSupportedException do
        WriteLn(E.Message);
    end;
    try
      TCommand.CreateSelf;
    except
      on E: ENotSupportedException do
        WriteLn(E.Message);
    end;
  end;
end.
