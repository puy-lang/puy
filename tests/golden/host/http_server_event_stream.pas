// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerEventStream;

// THttpServerResponse.EventStream: the head and the body as a client reads them (HTTP/1.1
// chunked through THTTPClient and TEventStreamReader, HTTP/1.0 until the close), the connection
// closed after the stream, keep-alive comments, the client's disconnection and the server's
// shutdown canceling the procedure (and the last event a finally block sends), a failure of the
// procedure, a HEAD request, the request body during the stream, and the argument checks.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpClient, Puy.Net.EventStream, Puy.Tasks, Puy.Isolates;

var
  Server: THttpServer;
  // The procedures that the server cancels tell the program here how they ended
  Ended: TChannel<string>;

// The next line without its LF; False at the end of the stream.
function ReadLine(const Stream: TStream; out Line: string): Boolean; overload;
begin
  Line := '';
  var B: TBytes;
  SetLength(B, 1);
  while Stream.Read(B, 0, 1) = 1 do
  begin
    if B[0] = 10 then
      Exit(True);
    Line := Line + Char(B[0]);
  end;
  Result := Line <> '';
end;

function ReadLine(const Stream: TStream): string; overload;
begin
  ReadLine(Stream, Result);
end;

procedure Send(const Stream: TStream; const S: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(S);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

// Sends an event every 100 ms until the server cancels it.
procedure Ticks(Writer: TEventStreamWriter);
begin
  var Outcome := 'returned';
  try
    try
      for var I := 1 to 1000 do
      begin
        Writer.Send('tick ' + IntToStr(I));
        Sleep(100);
      end;
    except
      on E: ECanceledError do
      begin
        Outcome := 'canceled';
        raise;
      end;
    end;
  finally
    // Runs while the cancellation unwinds: the write is not canceled again
    try
      Writer.Send('bye', 'goodbye');
      Ended.Send(Outcome + ', the last event went out');
    except
      on E: Exception do
        Ended.Send(Outcome + ', the last event failed: ' + E.ClassName);
    end;
  end;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/events' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        Writer.Send('first');
        var E := TServerSentEvent.Create('line 1'#10'line 2', 'update', '7');
        E.Retry := 3000;
        Writer.Send(E);
        Writer.Comment('a comment');
        Writer.Send('last', '', '8');
      end).WithHeader('X-Extra', 'yes'));
  if Request.Path = '/ticks' then
    Exit(THttpServerResponse.EventStream(Ticks));
  if Request.Path = '/quiet' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        Sleep(2500);
        Writer.Send('after 2500 ms');
        Sleep(400);
        Writer.Send('after 2900 ms');
      end));
  if Request.Path = '/fail' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        Writer.Send('before the failure');
        raise EInvalidOperation.Create('the event procedure failed');
      end));
  if Request.Path = '/body' then
  begin
    // The handler reads the body; the procedure cannot
    var Text := Request.ContentAsString;
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        try
          Request.ContentAsString;
        except
          on E: EStreamError do
            Writer.Send(E.Message, 'error');
        end;
        Writer.Send(Text, 'body');
      end));
  end;
  if Request.Path = '/head' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        WriteLn('not called for HEAD');
      end));
  if Request.Path = '/late' then
  begin
    // The server stops while the handler runs: the procedure is canceled at its first wait
    Server.Shutdown;
    Exit(THttpServerResponse.EventStream(Ticks));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function Start(const Options: THttpServerOptions): ITask;
begin
  Server := THttpServer.Create(Handle, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError: ', Request.Path, ': ', E.ClassName, ': ', E.Message);
    end;
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      WriteLn('OnResponse: ', Request.Path, ' ', Info.Status, ' ', Info.BodyBytes);
    end;
  Result := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
end;

function Open: TTcpClient;
begin
  Result := TTcpClient.Connect(Server.LocalEndPoints[0]);
end;

// Prints the head of the answer, line by line.
procedure PrintHead(const Client: TStream);
begin
  var Line := ReadLine(Client);
  while Line <> #13 do
  begin
    WriteLn('  ', Line.TrimRight);
    Line := ReadLine(Client);
  end;
end;

// Prints the rest of the connection, line by line, until the server closes it.
procedure PrintRest(const Client: TStream);
begin
  var Line: string;
  while ReadLine(Client, Line) do
    WriteLn(('  | ' + Line).TrimRight);
  WriteLn('  closed');
end;

procedure PrintEvents(const Reader: TEventStreamReader);
begin
  for var E in Reader do
    WriteLn('  ', E.Event, ' [', E.Data.Replace(#10, '|'), '] id=', E.Id, ' retry=', E.Retry);
  WriteLn('  end of the stream');
end;

begin
  Ended := TChannel<string>.Create(1);
  var Options := THttpServerOptions.Default;
  WriteLn('default heartbeat: ', Options.EventStreamHeartbeat);
  var Running := Start(Options);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Http := THTTPClient.Create;

  WriteLn('-- HTTP/1.1 through THTTPClient');
  var Response := Http.OpenStream('GET', Base + '/events');
  WriteLn('  ', Response.StatusCode, ' ', Response.HeaderValue('Content-Type'), ', ',
    Response.HeaderValue('Cache-Control'), ', ', Response.HeaderValue('Transfer-Encoding'), ', ',
    Response.HeaderValue('Connection'), ', X-Extra: ', Response.HeaderValue('X-Extra'));
  PrintEvents(TEventStreamReader.Create(Response.ContentStream));

  WriteLn('-- HTTP/1.0: the body ends with the connection');
  var Client := Open;
  Send(Client, 'GET /events HTTP/1.0'#13#10#13#10);
  PrintHead(Client);
  PrintRest(Client);
  Client.Close;

  WriteLn('-- a pipelined request is dropped');
  Client := Open;
  Send(Client, 'GET /events HTTP/1.1'#13#10'Host: a'#13#10#13#10 +
    'GET /events HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  PrintHead(Client);
  var Events := 0;
  var Line: string;
  while ReadLine(Client, Line) do
  begin
    if Line.StartsWith('HTTP/') then
      WriteLn('  a second answer');
    if Line.StartsWith('data: last') then
      Inc(Events);
  end;
  WriteLn('  streams: ', Events, ', closed');
  Client.Close;

  WriteLn('-- the client disconnects');
  Client := Open;
  Send(Client, 'GET /ticks HTTP/1.0'#13#10#13#10);
  PrintHead(Client);
  WriteLn('  ', ReadLine(Client));
  ReadLine(Client);
  WriteLn('  ', ReadLine(Client));
  Client.Close;
  WriteLn('  ', Ended.Receive);

  WriteLn('-- keep-alive comments');
  Options.EventStreamHeartbeat := 1000;
  Server.Shutdown;
  Running.Wait;
  Running := Start(Options);
  Client := Open;
  Send(Client, 'GET /quiet HTTP/1.0'#13#10#13#10);
  PrintHead(Client);
  PrintRest(Client);
  Client.Close;
  Options.EventStreamHeartbeat := 0;
  Server.Shutdown;
  Running.Wait;
  Running := Start(Options);
  WriteLn('-- no comments with 0');
  Client := Open;
  Send(Client, 'GET /quiet HTTP/1.0'#13#10#13#10);
  PrintHead(Client);
  PrintRest(Client);
  Client.Close;

  WriteLn('-- a failure of the procedure');
  Client := Open;
  Send(Client, 'GET /fail HTTP/1.0'#13#10#13#10);
  PrintHead(Client);
  PrintRest(Client);
  Client.Close;

  WriteLn('-- HEAD');
  Client := Open;
  Send(Client, 'HEAD /head HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  PrintHead(Client);
  PrintRest(Client);
  Client.Close;

  WriteLn('-- the request body');
  Client := Open;
  Send(Client, 'POST /body HTTP/1.0'#13#10'Content-Length: 5'#13#10#13#10'hello');
  PrintHead(Client);
  PrintRest(Client);
  Client.Close;

  WriteLn('-- arguments');
  try
    THttpServerResponse.EventStream(nil);
  except
    on E: EArgumentNilException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  try
    THttpServerResponse.EventStream(Ticks, 101);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
  var Bad := THttpServerOptions.Default;
  Bad.EventStreamHeartbeat := -1;
  try
    THttpServer.Create(Handle, Bad);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn('  ', E.ClassName, ': ', E.Message);
  end;

  WriteLn('-- shutdown cancels the stream');
  Client := Open;
  Send(Client, 'GET /ticks HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  PrintHead(Client);
  WriteLn('  ', ReadLine(Client));
  Server.Shutdown;
  WriteLn('  Shutdown returned');
  PrintRest(Client);
  WriteLn('  ', Ended.Receive);
  Running.Wait;
  WriteLn('  stopped');
  Client.Close;

  WriteLn('-- a stream that starts while the server stops');
  Running := Start(Options);
  Client := Open;
  Send(Client, 'GET /late HTTP/1.0'#13#10#13#10);
  PrintHead(Client);
  PrintRest(Client);
  WriteLn('  ', Ended.Receive);
  Running.Wait;
  WriteLn('  stopped');
  Client.Close;
end.
