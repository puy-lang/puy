program SupervisorChildren;

// TSupervisor in the browser (docs/spec/stdlib/Puy.Process/README.md 6.1, 8): the children are
// this program again. The restart policies and the limit, the lines of the children, two parts
// that talk over a named pipe, Restart, Signal and Kill from another task, a child that ignores
// SIGTERM, and a child of a child stopped with its group.

uses
  Puy.IO.Channels,
  Puy.Net.Transport,
  Puy.Process,
  Puy.Signals,
  Puy.Tasks,
  Puy.Workers,
  System.Generics.Collections,
  System.SysUtils;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');
  Address = 'pipe:supervisor-children';

var
  Lines: TList<string>;

procedure Collect(Name: string; IsStderr: Boolean; Line: string);
begin
  if IsStderr then
    Line := 'stderr ' + Line;
  Lines.Add(Name + ': ' + Line);
end;

function Child(const Name, Role: string; const Args: array of string;
  Policy: TRestartPolicy): TSupervisedChild;
begin
  Result := TSupervisedChild.CreateRole(Name, Role, Args);
  Result.Restart := Policy;
  Result.StartSeconds := 0;
  Result.Output := TChildOutput.Callback;
  Result.OnLine := Collect;
end;

procedure Show(const S: TSupervisor);
begin
  Lines.Sort;
  for var Line in Lines do
    WriteLn('  ', Line);
  Lines.Clear;
  for var Info in S.Status do
    WriteLn(Info.Name, ' ', States[Info.State], ' restarts=', Info.Restarts, ' ',
      Info.LastExit.ToString);
end;

{ The parts }

// Writes a line the supervisor waits for: the output of a child is a pipe, written out when full.
procedure Tell(const Line: string);
begin
  WriteLn(Line);
  Flush(Output);
end;

procedure RunPart;
begin
  var Role := TAppWorker.Role;
  if Role = 'exit' then
  begin
    WriteLn('exits with ', ParamStr(1));
    WriteLn(ErrOutput, 'said on stderr');
    Write('no newline');
    Halt(StrToInt(ParamStr(1)));
  end;
  if Role = 'counter' then
  begin
    var Listener := TTransport.Listen(Address);
    var Numbers := TRemoteChannel<Integer>.Create(Listener.AcceptStream(20000));
    Listener.Close;
    var Sum := 0;
    for var N in Numbers do
      Inc(Sum, N);
    Numbers.Send(Sum);
    Numbers.Close;
    WriteLn('sum ', Sum, ', parent nil ', TAppWorker.Parent = nil);
  end;
  if Role = 'sender' then
  begin
    var Numbers: TRemoteChannel<Integer> := nil;
    for var Attempt := 1 to 400 do
      try
        Numbers := TRemoteChannel<Integer>.Create(TTransport.Dial(Address));
        Break;
      except
        on EInOutError do
          Sleep(25);
      end;
    for var I := 1 to 4 do
      Numbers.Send(I);
    Numbers.Close;
    WriteLn('counted ', Numbers.Receive);
  end;
  if Role = 'server' then
  begin
    // Its own child is in its group, and gets the signals of the group too. It is waited for, as
    // in the browser the children left are killed when their parent ends.
    var Inner: TChildProcess := nil;
    if ParamStr(1) = 'family' then
      Inner := TSupervisedChild.CreateRole('inner', 'server', ['inner']).Command.Spawn;
    var Watcher := TSignals.Watch([TSignal.sigTerm, TSignal.sigUsr1]);
    Tell('ready ' + ParamStr(1));
    while Watcher.Receive = TSignal.sigUsr1 do
      Tell('usr1');
    if Inner <> nil then
      Inner.Wait;
    WriteLn('stopping ', ParamStr(1));
  end;
  if Role = 'stubborn' then
  begin
    var Watcher := TSignals.Watch([TSignal.sigTerm]);
    Tell('ready');
    while True do
      Watcher.Receive;
  end;
end;

{ The supervisor }

// Waits until Line came Count times.
procedure WaitLine(const Line: string; Count: Integer = 1);
begin
  while True do
  begin
    var Seen := 0;
    for var L in Lines do
      if L = Line then
        Inc(Seen);
    if Seen >= Count then
      Exit;
    Sleep(5);
  end;
end;

procedure WaitState(const S: TSupervisor; Index: Integer; State: TChildState);
begin
  while S.Status[Index].State <> State do
    Sleep(5);
end;

procedure Policies;
begin
  WriteLn('policies');
  var S := TSupervisor.Create;
  S.BackoffInitial := 5;
  S.MaxRestarts := 2;
  S.Add(Child('always', 'exit', ['3'], TRestartPolicy.Always));
  S.Add(Child('on-failure', 'exit', ['0'], TRestartPolicy.OnFailure));
  S.Add(Child('never', 'exit', ['4'], TRestartPolicy.Never));
  // The page has no such program: given up as any child that cannot start
  var Missing := Child('missing', 'exit', [], TRestartPolicy.OnFailure);
  Missing.Command := TCommand.Create('no-such-program');
  S.Add(Missing);
  try
    S.Run;
  except
    on E: ESupervisorError do
      WriteLn(E.Message);
  end;
  Show(S);
end;

procedure Prefixed;
begin
  WriteLn('prefixed');
  var S := TSupervisor.Create;
  var C := Child('web', 'exit', ['0'], TRestartPolicy.Never);
  C.Output := TChildOutput.Prefixed;
  S.Add(C);
  C := Child('quiet-one', 'exit', ['0'], TRestartPolicy.Never);
  C.Output := TChildOutput.Null;
  S.Add(C);
  S.Run;
end;

procedure Talk;
begin
  WriteLn('talk');
  var S := TSupervisor.Create;
  S.Add(Child('counter', 'counter', [], TRestartPolicy.Never));
  S.Add(Child('sender', 'sender', [], TRestartPolicy.Never));
  S.Run;
  Show(S);
end;

procedure Control;
begin
  WriteLn('control');
  var S := TSupervisor.Create;
  S.BackoffInitial := 5;
  S.Add(Child('server', 'server', ['family'], TRestartPolicy.Always));
  var Stubborn := Child('stubborn', 'stubborn', [], TRestartPolicy.Always);
  Stubborn.StopTimeout := 100;
  S.Add(Stubborn);
  var Supervising := TTask.Future(
    procedure
    begin
      S.Run;
    end
  );
  WaitLine('server: ready family');
  WaitLine('server: ready inner');
  WaitLine('stubborn: ready');

  S.Signal('server', TSignal.sigUsr1);
  WaitLine('server: usr1');
  var Pid := S.Status[0].Pid;
  S.Restart('server');
  WaitLine('server: ready family', 2);
  WaitLine('server: ready inner', 2);
  WriteLn('a new process: ', S.Status[0].Pid <> Pid);

  // Restarted as one that crashed
  S.Kill('stubborn');
  WaitLine('stubborn: ready', 2);
  WaitState(S, 1, TChildState.Running);
  WriteLn('killed: ', S.Status[1].LastExit.ToString);

  // The stubborn one is killed once its StopTimeout is over
  S.Stop;
  Supervising.Wait;
  Show(S);
end;

begin
  if TAppWorker.Role <> '' then
  begin
    RunPart;
    Exit;
  end;
  Lines := TList<string>.Create;
  Policies;
  Prefixed;
  Talk;
  // A line that never comes fails the case with the exception of the time limit
  TTask.WithTimeout(60000, Control);
  Lines.Free;
end.
