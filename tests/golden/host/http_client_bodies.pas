// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpClientBodies;

// Reading the body of a response: OpenStream reads it from the connection piece by piece,
// Get keeps it in memory, Limits.MaxBodySize stops a body that is too large, a response that
// ends with the connection or after 1xx answers (at most five), and a server that breaks the protocol.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpClient, Puy.Tasks;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/pieces' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        for var I := 1 to 3 do
        begin
          var Piece := TEncoding.UTF8.GetBytes('piece' + IntToStr(I) + ';');
          Body.Write(Piece, 0, Length(Piece));
        end;
      end, 'text/plain'));
  if Request.Path = '/eleven' then
    Exit(THttpServerResponse.Text('eleven char'));
  if Request.Path = '/ten' then
    Exit(THttpServerResponse.Text('ten chars!'));
  Result := THttpServerResponse.Text('hello');
end;

var
  RawTasks: TArray<ITask>;

// A server on a raw listener: reads one request head and answers Answer, then closes.
function Raw(const Answer: string): string;
begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  RawTasks := RawTasks + [TTask.Future(
    procedure
    begin
      var Connection := Listener.Accept;
      var Reader := THttpReader.Create(Connection, THttpLimits.ServerDefault);
      Reader.ReadRequestHead;
      Connection.WriteText(Answer);
      Connection.Close;
      Listener.Close;
    end)];
  Result := 'http://' + Listener.LocalEndPoint.ToString + '/raw';
end;

procedure Show(const Response: IHTTPResponse);
begin
  WriteLn(Response.StatusCode, ' ', Response.StatusText, ' length=', Response.ContentLength, ' [',
    Response.ContentAsString, ']');
end;

begin
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Client := THTTPClient.Create;

  WriteLn('-- OpenStream');
  var Streamed := Client.OpenStream('GET', Base + '/pieces');
  WriteLn(Streamed.StatusCode, ' length=', Streamed.ContentLength, ' can seek: ',
    Streamed.ContentStream.CanSeek);
  var Buffer: TBytes;
  SetLength(Buffer, 4);
  var N := Streamed.ContentStream.Read(Buffer, 0, Length(Buffer));
  WriteLn('first read: ', TEncoding.UTF8.GetString(Buffer, 0, N));
  WriteLn('the rest: ', Streamed.ContentAsString);
  WriteLn('again: ', Streamed.ContentAsString);
  WriteLn('read after the end: ', Streamed.ContentStream.Read(Buffer, 0, Length(Buffer)));
  try
    Streamed.ContentStream.Write(Buffer, 0, 1);
  except
    on E: EStreamError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Posted := Client.OpenStream('POST', Base + '/posted', TBytesStream.Create(TEncoding.UTF8.GetBytes('x')));
  WriteLn('POST: ', Posted.ContentAsString);
  Posted.ContentStream.Close;
  try
    Posted.ContentStream.Read(Buffer, 0, 1);
  except
    on E: EStreamError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  WriteLn('-- in memory');
  var Kept := Client.Get(Base + '/pieces');
  var Memory := Kept.ContentStream;
  WriteLn('size=', Memory.Size, ' position=', Memory.Position, ' can seek: ', Memory.CanSeek);
  WriteLn(Kept.ContentAsString, ' ', Length(Kept.ContentAsBytes));

  WriteLn('-- MaxBodySize');
  var Limits := THttpLimits.ClientDefault;
  Limits.MaxBodySize := 10;
  Client.Limits := Limits;
  Show(Client.Get(Base + '/ten'));
  try
    Client.Get(Base + '/eleven');
  except
    on E: ENetHTTPClientException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Client.Get(Base + '/pieces');
  except
    on E: ENetHTTPClientException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Large := Client.OpenStream('GET', Base + '/pieces');
  try
    Large.ContentAsBytes;
  except
    on E: ENetHTTPClientException do
      WriteLn('OpenStream: ', E.ClassName, ': ', E.Message);
  end;
  Client.Limits := THttpLimits.ClientDefault;

  WriteLn('-- the answer of a raw server');
  Show(Client.Get(Raw('HTTP/1.0 200 OK'#13#10'Content-Type: text/plain'#13#10#13#10'until the end')));
  Show(Client.Get(Raw('HTTP/1.1 103 Early Hints'#13#10'Link: </a>'#13#10#13#10 +
    'HTTP/1.1 100 Continue'#13#10#13#10 +
    'HTTP/1.1 200 Fine'#13#10'Content-Length: 5'#13#10#13#10'after')));
  var Five := '';
  for var I := 1 to 5 do
    Five := Five + 'HTTP/1.1 100 Continue'#13#10#13#10;
  Show(Client.Get(Raw(Five + 'HTTP/1.1 200 OK'#13#10'Content-Length: 4'#13#10#13#10'five')));
  try
    Client.Get(Raw(Five + 'HTTP/1.1 102 Processing'#13#10#13#10 +
      'HTTP/1.1 200 OK'#13#10'Content-Length: 3'#13#10#13#10'six'));
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Show(Client.Get(Raw('HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: x'#13#10#13#10'rest')));
  try
    Client.Get(Raw(''));
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Client.Get(Raw('HTTP/1.1 103 Early Hints'#13#10#13#10));
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Client.Get(Raw('HTTP/1.1 200 OK'#13#10'Content-Length: 1'#13#10'Transfer-Encoding: chunked'#13#10#13#10));
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ': ', E.Message, ' (', E.StatusCode, ')');
  end;
  try
    Client.Get(Raw('HTTP/1.1 200 OK'#13#10'Content-Length: 10'#13#10#13#10'short'));
  except
    on E: EHttpProtocolError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  TTask.WaitForAll(RawTasks);
  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('server stopped');
  end;
end.
