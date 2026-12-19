// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerUpgrade;

// THttpServerResponse.Upgrade answers with 101 and hands the connection to its procedure: the
// head it writes, the bytes sent along with the request, OnResponse, the requests it cannot
// upgrade (500), the argument checks, a failure of the procedure, and the second stage of
// Shutdown (OnShutdown, also for a connection upgraded while the server stops, and the cancel
// after ShutdownTimeout).
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Tasks;

var
  Server: THttpServer;

function ReadLine(const Stream: TStream): string;
begin
  Result := '';
  var B: TBytes;
  SetLength(B, 1);
  while Stream.Read(B, 0, 1) = 1 do
  begin
    if B[0] = 10 then
      Exit;
    Result := Result + Char(B[0]);
  end;
end;

procedure Send(const Stream: TStream; const S: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(S);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

// A line protocol: each line comes back upper-cased until `bye`.
procedure Shout(Connection: THttpUpgradedConnection);
begin
  Connection.OnShutdown :=
    procedure
    begin
      Send(Connection.Stream, 'server stopping'#10);
    end;
  var Line := ReadLine(Connection.Stream);
  while (Line <> 'bye') and (Line <> '') do
  begin
    Send(Connection.Stream, UpperCase(Line) + #10);
    Line := ReadLine(Connection.Stream);
  end;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/shout' then
    Exit(THttpServerResponse.Upgrade('shout', Shout).WithHeader('X-Extra', 'yes').WithHeader('Connection', 'close'));
  if Request.Path = '/fail' then
    Exit(THttpServerResponse.Upgrade('shout',
      procedure(Connection: THttpUpgradedConnection)
      begin
        raise EInvalidOperation.Create('the upgraded procedure failed');
      end));
  if Request.Path = '/deaf' then
    Exit(THttpServerResponse.Upgrade('shout',
      procedure(Connection: THttpUpgradedConnection)
      begin
        // Ignores the shutdown until the server cancels it
        Connection.OnShutdown :=
          procedure
          begin
            WriteLn('deaf: OnShutdown called');
          end;
        try
          ReadLine(Connection.Stream);
        except
          on E: ECanceledError do
          begin
            WriteLn('deaf: canceled');
            raise;
          end;
        end;
      end));
  if Request.Path = '/late' then
  begin
    // The server stops while the handler runs: the procedure learns of it when it sets OnShutdown
    Server.Shutdown;
    Exit(THttpServerResponse.Upgrade('shout',
      procedure(Connection: THttpUpgradedConnection)
      begin
        Connection.OnShutdown :=
          procedure
          begin
            WriteLn('late: OnShutdown called at once');
          end;
        WriteLn('late: after setting OnShutdown');
      end));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function Start: ITask;
begin
  Server := THttpServer.Create(Handle);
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

procedure Refused(const Request: string);
begin
  var Client := Open;
  Send(Client, Request);
  WriteLn('  ', ReadLine(Client).TrimRight);
  Client.Close;
end;

begin
  var Running := Start;

  WriteLn('-- the answer and the bytes after the head');
  var Client := Open;
  // The first line of the new protocol comes in the same write as the request
  Send(Client, 'GET /shout HTTP/1.1'#13#10'Host: a'#13#10#13#10'first'#10);
  PrintHead(Client);
  WriteLn(ReadLine(Client));
  Send(Client, 'second'#10);
  WriteLn(ReadLine(Client));
  Send(Client, 'bye'#10);
  WriteLn('closed after bye: ', ReadLine(Client) = '');
  Client.Close;

  WriteLn('-- requests that cannot be upgraded');
  Refused('GET /shout HTTP/1.0'#13#10#13#10);
  Refused('HEAD /shout HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  Refused('POST /shout HTTP/1.1'#13#10'Host: a'#13#10'Content-Length: 2'#13#10#13#10'ab');
  WriteLn('-- an empty body is no body');
  Client := Open;
  Send(Client, 'POST /shout HTTP/1.1'#13#10'Host: a'#13#10'Content-Length: 00'#13#10#13#10);
  WriteLn('  ', ReadLine(Client).TrimRight);
  PrintHead(Client);
  Send(Client, 'bye'#10);
  WriteLn('closed after bye: ', ReadLine(Client) = '');
  Client.Close;

  WriteLn('-- a failure of the procedure');
  Client := Open;
  Send(Client, 'GET /fail HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  WriteLn('  ', ReadLine(Client).TrimRight);
  PrintHead(Client);
  WriteLn('closed: ', ReadLine(Client) = '');
  Client.Close;

  WriteLn('-- arguments');
  try
    THttpServerResponse.Upgrade('a b', Shout);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
  try
    THttpServerResponse.Upgrade('shout', nil);
  except
    on E: EArgumentNilException do
      WriteLn(E.Message);
  end;
  var Response := THttpServerResponse.Upgrade('shout', Shout);
  WriteLn('status ', Response.Status);
  try
    Response.Status := 200;
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;

  WriteLn('-- shutdown');
  Client := Open;
  Send(Client, 'GET /shout HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  PrintHead(Client);
  Send(Client, 'x'#10);
  WriteLn(ReadLine(Client));
  Server.Shutdown;
  WriteLn('Shutdown returned');
  WriteLn(ReadLine(Client));
  Send(Client, 'bye'#10);
  WriteLn('closed: ', ReadLine(Client) = '');
  Client.Close;
  Running.Wait;
  WriteLn('stopped');

  WriteLn('-- upgraded while stopping');
  Running := Start;
  Client := Open;
  Send(Client, 'GET /late HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  WriteLn('  ', ReadLine(Client).TrimRight);
  Running.Wait;
  Client.Close;
  WriteLn('stopped');

  WriteLn('-- ShutdownTimeout');
  var Options := THttpServerOptions.Default;
  Options.ShutdownTimeout := 50;
  Server := THttpServer.Create(Handle, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  Client := Open;
  Send(Client, 'GET /deaf HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  WriteLn('  ', ReadLine(Client).TrimRight);
  PrintHead(Client);
  TTask.Yield;
  Server.Shutdown;
  Running.Wait;
  WriteLn('closed: ', ReadLine(Client) = '');
  Client.Close;
  WriteLn('stopped');
end.
