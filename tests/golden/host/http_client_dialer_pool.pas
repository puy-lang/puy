// puy-test: test-net, clock=0, random=12345
program HttpClientDialerPool;

// A recording dialer sees the connection timeout and a dial only when the origin has no idle
// connection. Assigning a dialer closes idle connections and retires connections still in use.
uses
  System.Classes, System.SysUtils, Puy.IO, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.HttpServer,
  Puy.Net.Sockets, Puy.Tasks;

type
  TRecordingDialer = class(TRefObject, IStreamDialer)
  private
    FInner: IStreamDialer;
    FName: string;
  public
    Calls: Integer;
    LastStream: TIOStream;
    constructor Create(const Name: string; const Inner: IStreamDialer);
    function Dial(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;

constructor TRecordingDialer.Create(const Name: string; const Inner: IStreamDialer);
begin
  inherited Create;
  FName := Name;
  FInner := Inner;
end;

function TRecordingDialer.Dial(Timeout: Integer): TIOStream;
begin
  Inc(Calls);
  WriteLn(FName, ' dial #', Calls, ': ', Timeout);
  LastStream := FInner.Dial(Timeout);
  Result := LastStream;
end;

function TRecordingDialer.Address: string;
begin
  Result := FInner.Address;
end;

function IsClosed(const Stream: TIOStream): Boolean;
begin
  try
    // A zero-byte read checks whether the stream is open without consuming any data.
    var Buffer: TBytes := nil;
    Stream.Read(Buffer, 0, 0);
    Result := False;
  except
    on E: EStreamError do
      Result := E.Message = 'the stream is closed';
  end;
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(Request.Path);
    end);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(procedure begin Server.Run; end);
  var EndPoint := Server.LocalEndPoints[0];
  var Base := 'http://' + EndPoint.ToString;
  var Inner: IStreamDialer := TTcpDialer.Create('127.0.0.1', EndPoint.Port);
  var First := TRecordingDialer.Create('first', Inner);
  var Second := TRecordingDialer.Create('second', Inner);
  var Client := THTTPClient.Create;
  Client.ProxySettings := TProxySettings.None;
  WriteLn('default dialer is nil: ', Client.Dialer = nil);
  Client.ConnectionTimeout := 1234;
  Client.ResponseTimeout := 5000;
  Client.Dialer := First;
  WriteLn(Client.Get(Base + '/one').ContentAsString);
  var Original := First.LastStream;
  WriteLn(Client.Get(Base + '/reused').ContentAsString);
  WriteLn(Client.Get('http://other.test:8080/other-origin').ContentAsString);
  var Idle := First.LastStream;
  var Active := Client.OpenStream('GET', Base + '/active');

  Client.Dialer := Second;
  WriteLn('idle closed: ', IsClosed(Idle), '; active closed: ', IsClosed(Original));
  WriteLn(Active.ContentAsString);
  WriteLn('finished stream closed: ', IsClosed(Original));
  Client.ConnectionTimeout := -1;
  WriteLn(Client.Get(Base + '/after-change').ContentAsString);

  var Previous := Second.LastStream;
  Client.Dialer := Second;
  WriteLn('closed on same assignment: ', IsClosed(Previous));
  WriteLn(Client.Get(Base + '/after-same').ContentAsString);

  Client.Dialer := nil;
  WriteLn('closed on reset: ', IsClosed(Second.LastStream), '; dialer is nil: ', Client.Dialer = nil);
  WriteLn(Client.Get(Base + '/direct').ContentAsString);
  Server.Shutdown;
  Running.Wait;
end.
