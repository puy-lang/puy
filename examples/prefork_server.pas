program PreforkServer;

// A pre-forked HTTP server: the parent listens on one port and a TSupervisor starts worker
// processes (this same program, started again with TCommand.CreateSelf) that all accept on
// that listener, which the parent passes to each with PassListener. Each worker takes it with
// TTcpListener.PassedListeners and serves it with THttpServer. The parent then sends a few
// requests and stops the workers. Where the workers cannot start (no way to start this program
// again, or a listener without an OS handle), the parent serves the requests itself.

uses
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Process,
  Puy.Tasks,
  System.SysUtils;

const
  WorkerCount = 2;
  RequestCount = 4;

// The handler of every server: it says who answered.
function Answer(const Name: string): THttpHandler;
begin
  Result :=
      function(const Request: THttpServerRequest): THttpServerResponse
      begin
        Result := THttpServerResponse.Text('hello from ' + Name);
      end;
end;

// A worker: serves the listener the parent passed until the supervisor stops it (SIGTERM,
// which THttpServer.Run handles by finishing the requests in progress).
procedure RunWorker(const Name: string);
begin
  var Listeners := TTcpListener.PassedListeners;
  if Length(Listeners) = 0 then
    raise EInvalidOperation.Create('the worker was started without a listener');
  var Server := THttpServer.Create(Answer(Name));
  Server.Listen(Listeners[0]);
  Server.Run;
end;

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

procedure SendRequests(const Base: string);
begin
  for var I := 1 to RequestCount do
  begin
    // A new client each time, so that each request opens its own connection.
    var Response := THTTPClient.Create.Get(Base + '/');
    WriteLn('request ', I, ': ', Response.StatusCode, ' ', Response.ContentAsString);
  end;
end;

procedure RunParent;
begin
  // Port 0 asks the OS for a free port.
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Base := 'http://' + Listener.LocalEndPoint.ToString;
  WriteLn('listening on ', Base);

  if not CanStartWorkers(Listener) then
  begin
    WriteLn('this host cannot start workers; serving in this process');
    var Server := THttpServer.Create(Answer('the parent'));
    Server.Listen(Listener);
    var Serving := TTask.Future(
      procedure
      begin
        Server.Run;
      end
    );
    SendRequests(Base);
    Server.Shutdown;
    Serving.Wait;
    Exit;
  end;

  var Supervisor := TSupervisor.Create;
  for var I := 1 to WorkerCount do
  begin
    var Name := 'worker ' + IntToStr(I);
    // Each start, and each restart, passes the parent's listener again.
    var Worker := TSupervisedChild.Create(
      'worker-' + IntToStr(I),
      TCommand.CreateSelf.Args(['--worker', Name]).PassListener(Listener)
    );
    Worker.StopTimeout := 2000;
    Supervisor.Add(Worker);
  end;
  var Supervising := TTask.Future(
    procedure
    begin
      Supervisor.Run;
    end
  );
  // The connections wait in the listener's queue until a worker accepts them.
  SendRequests(Base);
  Supervisor.Stop;
  Supervising.Wait;
  for var Info in Supervisor.Status do
    WriteLn(Info.Name, ': ', Info.LastExit.ToString);
  Listener.Close;
end;

begin
  if ParamStr(1) = '--worker' then
    RunWorker(ParamStr(2))
  else
    RunParent;
end.
