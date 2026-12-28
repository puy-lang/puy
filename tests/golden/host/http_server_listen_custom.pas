// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerListenCustom;

// A listener of the program: Run tries an EInOutError of AcceptStream again after a growing wait,
// raises any other failure and the failure of a closed listener, refuses a nil stream, and closes
// every listener although one fails to close. A stream that fails to close ends only itself.
uses
  System.SysUtils, System.Classes, System.Diagnostics, Puy.IO, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Tasks;

type
  TStubbornStream = class(TIOStream)
  private
    FInner: TIOStream;
  protected
    function ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    procedure CloseCore; override;
  public
    constructor Create(const Inner: TIOStream);
  end;

  TNextStream = reference to function: TIOStream;

  // Next makes each stream; Close fails when FailClose is set.
  TOwnListener = class(TRefObject, IStreamListener)
  private
    FNext: TNextStream;
    FFailClose: Boolean;
    FClosed: Boolean;
  public
    constructor Create(const Next: TNextStream; FailClose: Boolean = False);
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
    property Closed: Boolean read FClosed;
  end;

constructor TStubbornStream.Create(const Inner: TIOStream);
begin
  inherited Create;
  FInner := Inner;
end;

function TStubbornStream.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInner.Read(Buffer, Offset, Count);
end;

function TStubbornStream.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := FInner.Write(Buffer, Offset, Count);
end;

procedure TStubbornStream.CloseCore;
begin
  FInner.Close;
  raise EStreamError.Create('the stream does not close');
end;

constructor TOwnListener.Create(const Next: TNextStream; FailClose: Boolean);
begin
  inherited Create;
  FNext := Next;
  FFailClose := FailClose;
end;

function TOwnListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := FNext();
end;

procedure TOwnListener.Close;
begin
  FClosed := True;
  if FFailClose then
    raise EInvalidOperation.Create('the listener does not close');
end;

function TOwnListener.Address: string;
begin
  if FClosed then
    raise EInOutError.Create('the listener is closed');
  Result := 'own:';
end;

function Get(const Client: TIOStream; const Path: string): string;
begin
  var Bytes := TEncoding.UTF8.GetBytes('GET ' + Path +
    ' HTTP/1.1'#13#10'Host: x'#13#10'Connection: close'#13#10#13#10);
  Client.WriteBuffer(Bytes, Length(Bytes));
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  SetLength(Bytes, 200);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  Result := IntToStr(Head.StatusCode) + ' ' + TEncoding.UTF8.GetString(Bytes, 0, N);
end;

function NewServer: THttpServer;
begin
  Result := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('hello ' + Request.Path);
    end);
end;

// Runs a server on a listener of Next and on a TCP listener until Run fails.
procedure ShowFailure(const What: string; const Next: TNextStream);
begin
  var Server := NewServer;
  var Own := TOwnListener.Create(Next);
  var Tcp := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.Listen(Own);
  Server.Listen(Tcp);
  try
    Server.Run;
  except
    on E: Exception do WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
  Write('closed: ', Own.Closed);
  try
    Tcp.Address;
  except
    on E: EInOutError do WriteLn(', ', E.Message);
  end;
end;

begin
  // Transient failures, then the connections of an inner listener, then failures again: the wait
  // starts over after an accepted connection. Its streams fail to close.
  var Inner := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Clock := TStopwatch.StartNew;
  var Calls := 0;
  var Server := NewServer;
  var Own := TOwnListener.Create(
    function: TIOStream
    begin
      Inc(Calls);
      WriteLn('call ', Calls, ' at ', Clock.ElapsedMilliseconds, ' ms');
      if (Calls <= 3) or (Calls = 5) then
        raise EInOutError.Create('no descriptor is left');
      Result := TStubbornStream.Create(Inner.AcceptStream);
    end, True);
  var Tcp := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.Listen(Own);
  Server.Listen(Tcp);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  for var I := 1 to 2 do
  begin
    var Client := TTcpClient.Connect(Inner.LocalEndPoint);
    WriteLn(Get(Client, '/' + IntToStr(I)));
    Client.Close;
  end;
  Server.Shutdown;
  Running.Wait;
  Write('closed: ', Own.Closed);
  try
    Tcp.Address;
  except
    on E: EInOutError do WriteLn(', ', E.Message);
  end;

  ShowFailure('other exception',
    function: TIOStream
    begin
      raise EArgumentException.Create('a bug of the listener');
    end);
  // Not a cancellation of the server's own: Run fails instead of accepting no more in silence.
  ShowFailure('canceled inside',
    function: TIOStream
    begin
      raise ECanceledError.Create('an inner task was canceled');
    end);
  ShowFailure('nil',
    function: TIOStream
    begin
      Result := nil;
    end);

  // Closed by the program while the server waits: Run raises the failure and does not try again.
  Server := NewServer;
  var Unix := TUnixListener.Listen('/run/web.sock');
  Server.Listen(Unix);
  Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  Sleep(10);
  Unix.Close;
  try
    Running.Wait;
  except
    on E: Exception do WriteLn('closed outside: ', E.ClassName, ': ', E.Message);
  end;
end.
