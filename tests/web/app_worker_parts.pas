program AppWorkerParts;

// TAppWorker in the browser (docs/spec/stdlib/Puy.Workers/README.md 7): as on native targets
// (tests/cli/app_worker and app_worker_signal), a part is a child connected over a named pipe,
// here one of the tree of processes. The worker reports what it sees through the channel, so the
// output does not depend on how the two interleave their own writes.

uses
  Puy.IO.Channels,
  Puy.IO.Messages,
  Puy.IO.Pipes,
  Puy.Process,
  Puy.Tasks,
  Puy.Workers,
  System.Classes,
  System.SysUtils;

type
  TNote = record
    Text: string;
    Value: Integer;
  end;

function Note(const Text: string; Value: Integer = 0): TNote;
begin
  Result := Default(TNote);
  Result.Text := Text;
  Result.Value := Value;
end;

// The worker: tells what it was started with, then doubles each value until the parent closes.
procedure RunDoubler;
begin
  // Connections that do not send the token are turned away, one that sends nothing once its
  // time is up; the parent keeps waiting.
  var Silent := TNamedPipe.Connect(GetEnvironmentVariable('PUY_APP_PARENT'));
  var Stranger := TMessageStream.Create(TNamedPipe.Connect(GetEnvironmentVariable('PUY_APP_PARENT')));
  Stranger.SendMessage(TEncoding.UTF8.GetBytes('not the token'));
  var Notes := TRemoteChannel<TNote>.Create(TAppWorker.Parent);
  Notes.Send(Note('role ' + TAppWorker.Role, ParamCount));
  for var I := 1 to ParamCount do
    Notes.Send(Note('arg ' + ParamStr(I)));
  Notes.Send(Note('same parent', Ord(TAppWorker.Parent = Notes.Connection)));
  // A child of the worker does not take its role.
  Notes.Send(Note('grandchild ' + TCommand.CreateSelf.Arg('grandchild').Output.StdoutText.Trim));
  for var N in Notes do
    Notes.Send(Note('doubled', N.Value * 2));
  Notes.Close;
end;

begin
  if ParamStr(1) = 'grandchild' then
  begin
    Write('role "', TAppWorker.Role, '", parent ', TAppWorker.Parent = nil);
    Exit;
  end;
  if TAppWorker.Role = 'doubler' then
  begin
    RunDoubler;
    Exit;
  end;
  if TAppWorker.Role = 'quitter' then
    Halt(3);
  if TAppWorker.Role = 'late' then
  begin
    // Connects only after the parent gave up waiting once.
    Sleep(1500);
    TRemoteChannel<TNote>.Create(TAppWorker.Parent).Send(Note('late', 1));
    Exit;
  end;
  if TAppWorker.Role = 'waiter' then
  begin
    // Reads until the parent stops it.
    var Notes := TRemoteChannel<TNote>.Create(TAppWorker.Parent);
    for var N in Notes do
      Notes.Send(N);
    Exit;
  end;

  WriteLn('main: role "', TAppWorker.Role, '", parent nil ', TAppWorker.Parent = nil);

  var Doubler := TAppWorker.Start('doubler', ['first', 'second arg']);
  var Notes := TRemoteChannel<TNote>.Create(Doubler.Connection);
  WriteLn('same connection: ', Doubler.Connection = Notes.Connection);
  for var I := 1 to 5 do
  begin
    var N := Notes.Receive;
    WriteLn(N.Text, ' ', N.Value);
  end;
  for var I := 1 to 3 do
    Notes.Send(Note('', I));
  Notes.Close;
  for var N in Notes do
    WriteLn(N.Text, ' ', N.Value);
  Doubler.Wait;
  WriteLn('doubler exit code ', Doubler.ExitCode);

  // A worker that ends without connecting fails Connection, every time.
  var Quitter := TAppWorker.Start('quitter');
  for var I := 1 to 2 do
    try
      Notes := TRemoteChannel<TNote>.Create(Quitter.Connection);
    except
      on E: EInOutError do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  WriteLn('quitter exit code ', Quitter.ExitCode);

  // A wait that times out leaves the worker free to connect for the next Connection.
  var Late := TAppWorker.Start('late');
  try
    TTask.WithTimeout(
      200,
      procedure
      begin
        Notes := TRemoteChannel<TNote>.Create(Late.Connection);
      end
    );
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  WriteLn(TRemoteChannel<TNote>.Create(Late.Connection).Receive.Text);
  Late.Wait;

  // The exit code is there only once the worker ended; Terminate stops it.
  var Waiter := TAppWorker.Start('waiter');
  Notes := TRemoteChannel<TNote>.Create(Waiter.Connection);
  Notes.Send(Note('echo', 7));
  WriteLn('waiter echoes ', Notes.Receive.Value);
  try
    WriteLn(Waiter.ExitCode);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Waiter.Terminate;
  Waiter.Wait;
  WriteLn('waiter exit code ', Waiter.ExitCode);
  Waiter.Terminate;
  // The connection ends with the worker: as a message stream cut short, or as a broken pipe,
  // depending on when the end is seen.
  try
    Notes.Receive;
  except
    on EStreamError do
      WriteLn('connection ended');
    on EInOutError do
      WriteLn('connection ended');
  end;
end.
