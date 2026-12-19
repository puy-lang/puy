// puy-test: test-net, clock=0, random=12345
program WebSocketTransport;

// Over a loopback TCP connection: TTransport.Listen and TTransport.Dial with ws:// carry a
// TRemoteChannel through TMessageStream over TWebSocketStream (a message larger than
// MaxMessageSize goes as several WebSocket messages), and a TWebSocket of Connect and of
// THttpServer's Accept serves as the IMessageConnection of a TRemoteChannel, both sides closing
// one after the other.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Channels, Puy.IO.Messages, Puy.Net.Sockets,
  Puy.Net.HttpServer, Puy.Net.Transport, Puy.Net.WebSocket, Puy.Tasks;

type
  TJob = record
    Name: string;
    Data: TBytes;
  end;

function Job(const Name: string; Size: Integer): TJob;
begin
  Result := Default(TJob);
  Result.Name := Name;
  SetLength(Result.Data, Size);
  for var I := 0 to Size - 1 do
    Result.Data[I] := I mod 251;
end;

function Checksum(const Data: TBytes): Integer;
begin
  Result := 0;
  for var B in Data do
    Result := (Result * 31 + B) mod 1000003;
end;

// Answers each job with its name and checksum, then closes its side.
procedure Answer(const Channel: TRemoteChannel<TJob>);
begin
  for var Got in Channel do
    Channel.Send(Job(Got.Name + ' ' + IntToStr(Length(Got.Data)) + ' ' +
      IntToStr(Checksum(Got.Data)), 0));
  Channel.Close;
end;

procedure Ask(const Channel: TRemoteChannel<TJob>);
begin
  Channel.Send(Job('small', 10));
  Channel.Send(Job('large', 3 * 1024 * 1024));
  Channel.Close;
  for var Reply in Channel do
    WriteLn('reply: ', Reply.Name);
  WriteLn('expected large checksum: ', Checksum(Job('large', 3 * 1024 * 1024).Data));
end;

procedure OverTransport;
begin
  WriteLn('-- TTransport with ws://');
  var Listener := TTransport.Listen('ws://127.0.0.1:0/jobs');
  WriteLn('listener: ', Listener.Address);
  var Server := TTask.Future(
    procedure
    begin
      var Stream := Listener.AcceptStream(5000);
      var Options := TMessageStreamOptions.Default;
      Answer(TRemoteChannel<TJob>.Create(TMessageStream.Create(Stream, Options)));
    end);
  var Dialer := TTransport.Dialer(Listener.Address);
  WriteLn('dialer: ', Dialer.Address);
  var Stream := Dialer.Dial(5000);
  WriteLn(Stream.ClassName);
  Ask(TRemoteChannel<TJob>.Create(Stream));
  Server.Wait;
  Listener.Close;
end;

var
  Served: TRemoteChannel<TJob>;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Options := TWebSocketAcceptOptions.Default;
  Options.WebSocket.MaxMessageSize := 4 * 1024 * 1024;
  Result := TWebSocket.Accept(Request, Options,
    procedure(Ws: TWebSocket)
    begin
      Answer(TRemoteChannel<TJob>.Create(Ws));
      WriteLn('server end: ', Ord(Ws.State), ' ', Ws.CloseCode);
    end);
end;

procedure OverConnection;
begin
  WriteLn('-- TWebSocket as the connection of a TRemoteChannel');
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Options := TWebSocketClientOptions.Default;
  Options.WebSocket.MaxMessageSize := 4 * 1024 * 1024;
  var Ws := TWebSocket.Connect('ws://' + Server.LocalEndPoints[0].ToString + '/', Options);
  Ask(TRemoteChannel<TJob>.Create(Ws));
  WriteLn('client end: ', Ord(Ws.State), ' ', Ws.CloseCode);
  Server.Shutdown;
  Running.Wait;
end;

begin
  OverTransport;
  OverConnection;
end.
