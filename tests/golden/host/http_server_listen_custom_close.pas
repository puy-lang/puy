// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerListenCustomClose;

// Run does not return before a listener whose Close waits is closed, whoever began the shutdown.
// A listener that answers its close with nil does not fail the shutdown, and a stream that is
// already closed ends only itself.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Tasks;

type
  // Accepts from Inner and waits 50 ms in Close. SwallowClose turns a failure of Inner into nil,
  // and CloseFirst returns the first stream closed.
  TSlowListener = class(TRefObject, IStreamListener)
  private
    FInner: TTcpListener;
    FSwallowClose: Boolean;
    FCloseFirst: Boolean;
    FClosed: Boolean;
  public
    constructor Create(SwallowClose, CloseFirst: Boolean);
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
    property Inner: TTcpListener read FInner;
    property Closed: Boolean read FClosed;
  end;

constructor TSlowListener.Create(SwallowClose, CloseFirst: Boolean);
begin
  inherited Create;
  FInner := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  FSwallowClose := SwallowClose;
  FCloseFirst := CloseFirst;
end;

function TSlowListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  try
    Result := FInner.AcceptStream(Timeout);
  except
    on EInOutError do
      if FSwallowClose then
        Result := nil
      else
        raise;
  end;
  if FCloseFirst and (Result <> nil) then
  begin
    FCloseFirst := False;
    Result.Close;
  end;
end;

procedure TSlowListener.Close;
begin
  FInner.Close;
  Sleep(50);
  FClosed := True;
end;

function TSlowListener.Address: string;
begin
  Result := FInner.Address;
end;

function Get(const Target: TIPEndPoint; const Path: string): string;
begin
  var Client := TTcpClient.Connect(Target);
  Client.WriteText('GET ' + Path + ' HTTP/1.1'#13#10'Host: x'#13#10'Connection: close'#13#10#13#10);
  var Bytes: TBytes;
  SetLength(Bytes, 12);
  var N := Client.Read(Bytes, 0, Length(Bytes));
  Result := '[' + TEncoding.UTF8.GetString(Bytes, 0, N) + ']';
end;

procedure Show(const What: string; const Listener: TSlowListener; ShutdownTimeout: Integer;
  const Act: TProc<THttpServer, ITask>);
begin
  var Options := THttpServerOptions.Default;
  Options.ShutdownTimeout := ShutdownTimeout;
  var Server: THttpServer := nil;
  Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      if Request.Path = '/stop' then
        Server.Shutdown;
      Result := THttpServerResponse.Text('ok');
    end, Options);
  Server.Listen(Listener);
  var Running := TTask.Future(
    procedure
    begin
      try
        Server.Run;
        WriteLn(What, ': Run returned, closed=', Listener.Closed);
      except
        on E: Exception do
          WriteLn(What, ': ', E.ClassName, ': ', E.Message, ', closed=', Listener.Closed);
      end;
    end);
  Sleep(10);
  Act(Server, Running);
  Running.Wait;
  // The handler holds the server
  Server := nil;
end;

begin
  var Listener := TSlowListener.Create(False, False);
  Show('another task', Listener, 10000,
    procedure(Server: THttpServer; Running: ITask)
    begin
      Server.Shutdown;
      WriteLn('Shutdown returned, closed=', Listener.Closed);
    end);

  // The shutdown cancels the task of the handler that asked for it.
  Listener := TSlowListener.Create(False, False);
  Show('handler', Listener, 0,
    procedure(Server: THttpServer; Running: ITask)
    begin
      WriteLn('answer: ', Get(Listener.Inner.LocalEndPoint, '/stop'));
    end);

  // Canceled while the listener closes.
  Listener := TSlowListener.Create(False, False);
  Show('canceled', Listener, 10000,
    procedure(Server: THttpServer; Running: ITask)
    begin
      Server.Shutdown;
      Sleep(20);
      Running.Cancel;
    end);

  Listener := TSlowListener.Create(True, False);
  Show('nil at the close', Listener, 10000,
    procedure(Server: THttpServer; Running: ITask)
    begin
      Server.Shutdown;
    end);

  Listener := TSlowListener.Create(False, True);
  Show('closed stream', Listener, 10000,
    procedure(Server: THttpServer; Running: ITask)
    begin
      WriteLn('first: ', Get(Listener.Inner.LocalEndPoint, '/'));
      WriteLn('second: ', Get(Listener.Inner.LocalEndPoint, '/'));
      Server.Shutdown;
    end);
end.
