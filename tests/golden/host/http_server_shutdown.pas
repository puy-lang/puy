// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerShutdown;

// Shutdown closes listeners and idle connections, drains one response per active connection,
// and lets the same server run again after Listen.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Isolates, Puy.Tasks;

const
  Loopback = '127.0.0.1:0';
  GetIdle = 'GET /idle HTTP/1.1'#13#10'Host: a'#13#10#13#10;
  PartialHead = 'GET /partial HTTP/1.1'#13#10'Host: a';

function ReadReply(const Reader: THttpReader): string;
begin
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  var Bytes: TBytes;
  SetLength(Bytes, 100);
  var Text := '';
  var N := Body.Read(Bytes, 0, Length(Bytes));
  while N > 0 do
  begin
    Text := Text + TEncoding.UTF8.GetString(Bytes, 0, N);
    N := Body.Read(Bytes, 0, Length(Bytes));
  end;
  Result := IntToStr(Head.StatusCode) + ' [' + Head.Headers.Value('Connection') + '] ' + Text;
end;

function Start(const Server: THttpServer): ITask;
begin
  Server.Listen(TIPEndPoint.Parse(Loopback));
  Result := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
end;

procedure FinishPartial(const Kind: string; const Client: TTcpClient; const Reader: THttpReader);
begin
  Client.WriteText(#13#10#13#10);
  WriteLn(ReadReply(Reader));
  WriteLn(Kind, ' closed: ', Reader.ReadResponseHead = nil);
end;

procedure Drain(const Server: THttpServer; const Entered, Proceed: TChannel<Boolean>);
begin
  Server.Shutdown;
  var Running := Start(Server);
  var EndPoint := Server.LocalEndPoints[0];
  var Idle := TTcpClient.Connect(EndPoint);
  var Silent := TTcpClient.Connect(EndPoint);
  var Chunked := TTcpClient.Connect(EndPoint);
  var Fixed := TTcpClient.Connect(EndPoint);
  var Active := TTcpClient.Connect(EndPoint);
  Idle.WriteText(GetIdle);
  WriteLn(ReadReply(THttpReader.Create(Idle, THttpLimits.ClientDefault)));
  // Leave a partial next head in the server's read-ahead after each kind of request body.
  Chunked.WriteText('POST /idle HTTP/1.1'#13#10'Host: a'#13#10'Transfer-Encoding: chunked'#13#10#13#10 +
    '1'#13#10'x'#13#10'0'#13#10#13#10 + PartialHead);
  var ChunkedReader := THttpReader.Create(Chunked, THttpLimits.ClientDefault);
  WriteLn(ReadReply(ChunkedReader));
  Fixed.WriteText('POST /fixed HTTP/1.1'#13#10'Host: a'#13#10'Content-Length: 1'#13#10#13#10'x' + PartialHead);
  var FixedReader := THttpReader.Create(Fixed, THttpLimits.ClientDefault);
  WriteLn(ReadReply(FixedReader));
  // Leave an unread body on the active request. Shutdown must send the response without
  // waiting for that body, and must override HTTP/1.0 keep-alive.
  Active.WriteText('POST /active HTTP/1.0'#13#10'Connection: keep-alive'#13#10 +
    'Content-Length: 5'#13#10#13#10);
  Entered.Receive;
  Server.Shutdown;
  Server.Shutdown;
  WriteLn('shutdown returned');
  var Rest: TBytes;
  SetLength(Rest, 1);
  WriteLn('idle closed: ', Idle.Read(Rest, 1));
  WriteLn('silent closed: ', Silent.Read(Rest, 1));
  try
    TTcpClient.Connect(EndPoint);
  except
    on E: ESocketError do
      WriteLn(E.Message);
  end;
  FinishPartial('chunked pipeline', Chunked, ChunkedReader);
  FinishPartial('fixed pipeline', Fixed, FixedReader);
  Proceed.Send(True);
  WriteLn(ReadReply(THttpReader.Create(Active, THttpLimits.ClientDefault)));
  WriteLn('active closed: ', Active.Read(Rest, 1));
  Running.Wait;
  WriteLn('Run returned');
  Server.Shutdown;
end;

procedure Pipeline(const Server: THttpServer);
begin
  var Running := Start(Server);
  var Client := TTcpClient.Connect(Server.LocalEndPoints[High(Server.LocalEndPoints)]);
  Client.WriteText('GET /stop HTTP/1.1'#13#10'Host: a'#13#10#13#10 + GetIdle);
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  WriteLn(ReadReply(Reader));
  WriteLn('pipeline closed: ', Reader.ReadResponseHead = nil);
  Running.Wait;
end;

procedure FinishWriter(const Server: THttpServer; const Proceed: TChannel<Boolean>);
begin
  var Running := Start(Server);
  var Client := TTcpClient.Connect(Server.LocalEndPoints[High(Server.LocalEndPoints)]);
  Client.WriteText('GET /writer HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  WriteLn('writer head: ', Head.StatusCode, ' [', Head.Headers.Value('Connection'), ']');
  Server.Shutdown;
  Proceed.Send(True);
  var Bytes: TBytes;
  SetLength(Bytes, 8);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  WriteLn('writer body: ', TEncoding.UTF8.GetString(Bytes, 0, N));
  WriteLn('writer body ended: ', Body.Read(Bytes, 0, Length(Bytes)));
  WriteLn('writer closed: ', Reader.ReadResponseHead = nil);
  Running.Wait;
end;

begin
  var Options := THttpServerOptions.Default;
  WriteLn('defaults: ', Options.HandleSignals, ' ', Options.ShutdownTimeout);
  var Zero := Default(THttpServerOptions);
  WriteLn('zero: ', Zero.HandleSignals, ' ', Zero.ShutdownTimeout);
  Options.HandleSignals := False;
  Options.MaxConnections := 5;
  var Entered := TChannel<Boolean>.Create(1);
  var Proceed := TChannel<Boolean>.Create(1);
  var Server: THttpServer := nil;
  var Handler: THttpHandler :=
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      if Request.Path = '/active' then
      begin
        Entered.Send(True);
        Proceed.Receive;
      end;
      if Request.Path = '/stop' then
        Server.Shutdown;
      if Request.Path = '/fixed' then
        Exit(THttpServerResponse.Text('body: ' + Request.ContentAsString));
      if Request.Path = '/writer' then
        Exit(THttpServerResponse.Writer(
          procedure(Body: TStream)
          begin
            Proceed.Receive;
            Body.WriteText('finished');
          end, 'text/plain'));
      Result := THttpServerResponse.Text(Request.Path);
    end;
  Server := THttpServer.Create(Handler, Options);
  Drain(Server, Entered, Proceed);
  Pipeline(Server);
  FinishWriter(Server, Proceed);
  Server := nil;
  Options.ShutdownTimeout := -2;
  try
    THttpServer.Create(Handler, Options);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn(E.Message);
  end;
end.
