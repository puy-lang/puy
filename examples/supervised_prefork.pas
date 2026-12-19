program SupervisedPrefork;

// A pre-forked HTTP server under a supervisor, in the style of gunicorn: the parent listens on one
// port, and a TSupervisor runs worker processes (this same program, started with the role "web"
// through TSupervisedChild.CreateRole) that all accept on that listener, passed to each with
// PassListener. The OS hands each new connection to one of the workers, so the requests run on
// several cores. A worker that fails is started again with the same listener, so the port stays
// open while it restarts.
//
//   puy run supervised_prefork.pas               -> a short demonstration that stops by itself
//   puy run supervised_prefork.pas -- --serve    -> serve on PORT (default 8080) with one worker
//                                                   per core (WORKERS) until Ctrl+C
//
// --serve listens on the loopback address only, because /crash and a large /primes let any
// client take the workers down or keep them busy. Set HOST (for example to ::) to accept
// connections from other machines.
//
// The endpoints are GET / (who answered), GET /primes?n=... (count the primes below n in the
// worker) and GET /crash (the worker exits with code 1, so that the supervisor restarts it).
// Where the workers cannot start (no way to start this program again, or a listener without an
// OS handle), the parent serves the requests itself.

uses
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.OS,
  Puy.Platform,
  Puy.Process,
  Puy.Tasks,
  Puy.Workers,
  System.Diagnostics,
  System.SysUtils;

const
  WorkerRole = 'web';
  DemoWorkerCount = 2;
  DefaultPort = 8080;

var
  // The worker's name (web1, web2, ...), or 'the parent' when the parent serves the requests.
  ServerName: string;

{ The handler }

function IsPrime(N: Integer): Boolean;
begin
  if N < 2 then
    Exit(False);
  if N mod 2 = 0 then
    Exit(N = 2);
  var D := 3;
  while D * D <= N do
  begin
    if N mod D = 0 then
      Exit(False);
    Inc(D, 2);
  end;
  Result := True;
end;

// Yields now and then, so that the other connections of the same worker still get answered
// while a long count runs.
function CountPrimes(N: Integer): Integer;
begin
  Result := 0;
  for var K := 0 to N - 1 do
  begin
    if IsPrime(K) then
      Inc(Result);
    if K mod 50000 = 0 then
      TTask.Yield;
  end;
end;

function HandleRequest(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/' then
    Exit(THttpServerResponse.Text(Format('hello from %s (pid %d)', [ServerName, GetProcessId])));

  if Request.Path = '/primes' then
  begin
    var N := StrToIntDef(Request.QueryParam('n'), 100000);
    if (N < 1) or (N > 100000000) then
      Exit(THttpServerResponse.Text('n must be from 1 to 100000000', 400));
    var Watch := TStopwatch.StartNew;
    var Count := CountPrimes(N);
    Exit(
      THttpServerResponse.Text(
        Format(
          '%s counted %d primes below %d in %d ms',
          [ServerName, Count, N, Watch.ElapsedMilliseconds]
        )
      )
    );
  end;

  // Only a worker process may go down: the supervisor starts it again.
  if (Request.Path = '/crash') and (TAppWorker.Role = WorkerRole) then
  begin
    // Answer first, then fail a moment later.
    TTask.Detached(
      procedure
      begin
        Sleep(100);
        Halt(1);
      end
    );
    // The name and the pid of the worker that goes down, for the demonstration to wait on.
    Exit(THttpServerResponse.Text(Format('%s %d', [ServerName, GetProcessId])));
  end;

  Result := THttpServerResponse.Text('not found', 404);
end;

function NewServer: THttpServer;
begin
  Result := THttpServer.Create(HandleRequest);
  Result.OnResponse :=
      procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
      begin
        WriteLn(Request.Method, ' ', Request.Target, ' -> ', Info.Status);
      end;
end;

{ A worker process }

procedure RunWorker;
begin
  ServerName := ParamStr(1);
  var Listeners := TTcpListener.PassedListeners;
  if Length(Listeners) = 0 then
    raise EInvalidOperation.Create('the worker was started without a listener');
  var Server := NewServer;
  Server.Listen(Listeners[0]);
  WriteLn(ServerName, ' (pid ', GetProcessId, ') accepting');
  // Run returns on SIGTERM from the supervisor, once the requests in progress are answered.
  Server.Run;
  WriteLn(ServerName, ' stopped');
end;

{ The parent }

// Whether this host can start the workers: they need this program started again, and the
// listener's OS handle to inherit.
function CanStartWorkers(const Listener: TTcpListener): Boolean;
begin
  try
    TCommand.CreateSelf;
    Listener.OSHandle;
    Result := True;
  except
    on ENotSupportedException do
      Result := False;
  end;
end;

function NewSupervisor(const Listener: TTcpListener; WorkerCount: Integer): TSupervisor;
begin
  Result := TSupervisor.Create;
  // Give a worker up when it fails more than 5 times within 60 s.
  Result.MaxRestarts := 5;
  Result.RestartPeriod := 60000;
  Result.BackoffInitial := 200;
  Result.BackoffMax := 5000;
  for var I := 1 to WorkerCount do
  begin
    var Name := 'web' + IntToStr(I);
    var Worker := TSupervisedChild.CreateRole(Name, WorkerRole, [Name]);
    // Each start, and each restart, passes the same listener again. The worker's standard
    // output is a pipe to the supervisor, which Puy buffers fully by default; line buffering
    // shows each line as soon as it is written.
    Worker.Command.PassListener(Listener).Env('PUY_STDOUT_BUFFERING', 'line');
    Worker.Restart := TRestartPolicy.OnFailure;
    // Longer than THttpServer's ShutdownTimeout (10 s), so a stopping worker can finish.
    Worker.StopTimeout := 15000;
    Result.Add(Worker);
  end;
end;

function Get(const Url: string): string;
begin
  // A new client each time, so that each request opens its own connection.
  Result := THTTPClient.Create.Get(Url).ContentAsString;
end;

function FindChild(const S: TSupervisor; const Name: string): TChildInfo;
begin
  for var Info in S.Status do
    if Info.Name = Name then
      Exit(Info);
  raise EArgumentException.Create('no worker named ' + Name);
end;

// Waits until the supervisor has started the worker again, in a new process.
procedure WaitForRestart(const S: TSupervisor; const Name: string; OldPid: Cardinal);
begin
  TTask.WithTimeout(
    10000,
    procedure
    begin
      while True do
      begin
        var Info := FindChild(S, Name);
        if (Info.Pid <> OldPid) and (Info.State in [TChildState.Starting, TChildState.Running]) then
          Exit;
        Sleep(20);
      end;
    end
  );
end;

procedure PrintStatus(const S: TSupervisor);
begin
  for var Info in S.Status do
    WriteLn(Info.Name, ': restarts ', Info.Restarts, ', last ', Info.LastExit.ToString);
end;

// The demonstration where the workers cannot start: the parent serves a few requests itself.
procedure DemoInProcess(const Listener: TTcpListener; const Base: string);
begin
  WriteLn('this host cannot start workers; serving in this process');
  ServerName := 'the parent';
  var Server := NewServer;
  Server.Listen(Listener);
  var Serving := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );
  WriteLn(Get(Base + '/'));
  WriteLn(Get(Base + '/primes?n=20000'));
  Server.Shutdown;
  Serving.Wait;
end;

procedure Demo;
begin
  // Port 0 asks the OS for a free port.
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Base := 'http://' + Listener.LocalEndPoint.ToString;
  WriteLn('listening on ', Base);
  if not CanStartWorkers(Listener) then
  begin
    DemoInProcess(Listener, Base);
    Exit;
  end;

  var S := NewSupervisor(Listener, DemoWorkerCount);
  var Supervising := TTask.Future(
    procedure
    begin
      S.Run;
    end
  );

  // The connections wait in the listener's queue until a worker accepts them.
  for var I := 1 to 3 do
    WriteLn(Get(Base + '/'));

  // Requests at the same time run in parallel when different workers take them.
  var Counts: TArray<IFuture<string>>;
  SetLength(Counts, DemoWorkerCount);
  for var I := 0 to High(Counts) do
    Counts[I] := TTask.Future<string>(
      function: string
      begin
        Result := Get(Base + '/primes?n=200000');
      end
    );
  for var Count in Counts do
    WriteLn(Count.Value);

  // One worker goes down; the others keep answering, and the supervisor starts it again.
  // The worker answers with its name and pid: read the pid from the answer, not from Status,
  // which may already show the restarted worker.
  var Crashed := Get(Base + '/crash').Split([' ']);
  var Name := Crashed[0];
  var OldPid := Cardinal(StrToInt(Crashed[1]));
  WriteLn(Name, ' (pid ', OldPid, ') is going down');
  WaitForRestart(S, Name, OldPid);
  WriteLn(Name, ' was started again');
  for var I := 1 to 3 do
    WriteLn(Get(Base + '/'));

  S.Stop;
  Supervising.Wait;
  PrintStatus(S);
  Listener.Close;
end;

procedure Serve;
begin
  var Port := StrToIntDef(GetEnvironmentVariable('PORT'), DefaultPort);
  var WorkerCount := StrToIntDef(GetEnvironmentVariable('WORKERS'), TCapabilities.ParallelThreads);
  if WorkerCount < 1 then
    WorkerCount := 1;
  // Loopback only by default; HOST (for example ::) accepts connections from other machines.
  var Address := TIPAddress.Loopback;
  var Host := GetEnvironmentVariable('HOST');
  if Host <> '' then
    Address := TIPAddress.Parse(Host);
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(Address, Port));
  WriteLn('listening on ', Listener.LocalEndPoint.ToString, '; Ctrl+C stops');
  if not CanStartWorkers(Listener) then
  begin
    WriteLn('this host cannot start workers; serving in this process');
    ServerName := 'the parent';
    var Server := NewServer;
    Server.Listen(Listener);
    Server.Run;
    Exit;
  end;

  var S := NewSupervisor(Listener, WorkerCount);
  WriteLn('starting ', WorkerCount, ' workers');
  try
    // Returns on Ctrl+C (SIGINT) or SIGTERM, once every worker has stopped.
    S.Run;
  finally
    Listener.Close;
  end;
  PrintStatus(S);
end;

begin
  if TAppWorker.Role = WorkerRole then
    RunWorker
  else if ParamStr(1) = '--serve' then
    Serve
  else
    Demo;
end.
