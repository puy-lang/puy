// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerTimeouts;

// The timeouts of THttpServerOptions over the runner's loopback network: a head that does not
// arrive in ReadHeaderTimeout gets 408, a quiet persistent connection closes after IdleTimeout
// without an answer, a body read slower than ReadTimeout gets 408, a write slower than
// WriteTimeout closes the connection, and MaxConnections holds back the next connection.

uses
  System.SysUtils, System.Classes, System.Diagnostics, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Tasks;

function ReadRest(const Client: TTcpClient): string;
begin
  Result := '';
  var Bytes: TBytes;
  SetLength(Bytes, 256);
  var N := Client.Read(Bytes, 0, Length(Bytes));
  while N > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Bytes, 0, N);
    N := Client.Read(Bytes, 0, Length(Bytes));
  end;
  Result := StringReplace(Result, #13#10, ' | ', [TReplaceFlag.rfReplaceAll]);
end;

procedure Show(const What: string; const Clock: TStopwatch; const Text: string);
begin
  WriteLn(What, ' after ', Clock.ElapsedMilliseconds, ' ms: ', Text);
end;

begin
  var Options := THttpServerOptions.Default;
  Options.ReadHeaderTimeout := 100;
  Options.ReadTimeout := 200;
  Options.WriteTimeout := 300;
  Options.IdleTimeout := 400;
  Options.MaxConnections := 1;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      if Request.Path = '/big' then
        Exit(THttpServerResponse.Writer(
          procedure(Body: TStream)
          begin
            var Bytes: TBytes;
            SetLength(Bytes, 65536);
            while True do
              Body.WriteBuffer(Bytes, Length(Bytes));
          end, 'application/octet-stream'));
      Result := THttpServerResponse.Text('got ' + IntToStr(Length(Request.ContentAsString)));
    end, Options);
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError: ', E.ClassName);
    end;
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Target := Server.LocalEndPoints[0];
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  // Half a head: 408 after ReadHeaderTimeout.
  var Clock := TStopwatch.StartNew;
  var Client := TTcpClient.Connect(Target);
  Client.WriteText('GET / HTTP/1.1'#13#10);
  Show('head', Clock, ReadRest(Client));

  // A quiet connection after a request: closed after IdleTimeout, with no answer.
  Client := TTcpClient.Connect(Target);
  Client.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  Reader.DiscardBody(Reader.OpenResponseBody(Head, 'GET'));
  Clock := TStopwatch.StartNew;
  Show('idle', Clock, '[' + ReadRest(Client) + ']');

  // Half a body: 408 after ReadTimeout.
  Client := TTcpClient.Connect(Target);
  Client.WriteText('POST / HTTP/1.1'#13#10'Host: a'#13#10'Content-Length: 10'#13#10#13#10'abc');
  Clock := TStopwatch.StartNew;
  Show('body', Clock, ReadRest(Client));

  // A client that does not read: the write gives up after WriteTimeout and the connection
  // closes; the failure is not an error of the handler.
  Client := TTcpClient.Connect(Target);
  Client.WriteText('GET /big HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  var Total: Int64 := 0;
  Sleep(1000);
  var Bytes: TBytes;
  SetLength(Bytes, 65536);
  var N := Client.Read(Bytes, 0, Length(Bytes));
  while N > 0 do
  begin
    Total := Total + N;
    N := Client.Read(Bytes, 0, Length(Bytes));
  end;
  WriteLn('write: the connection closed after some bytes: ', Total > 0);

  // MaxConnections = 1: the second connection waits until the first one ends.
  var First := TTcpClient.Connect(Target);
  First.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  Reader := THttpReader.Create(First, THttpLimits.ClientDefault);
  Head := Reader.ReadResponseHead;
  Reader.DiscardBody(Reader.OpenResponseBody(Head, 'GET'));
  var Second := TTcpClient.Connect(Target);
  Clock := TStopwatch.StartNew;
  Second.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10);
  var Answer := ReadRest(Second);
  Show('second', Clock, Copy(Answer, 1, Pos(' | ', Answer) - 1));

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('stopped');
  end;
end.
