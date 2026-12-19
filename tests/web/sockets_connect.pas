program SocketsConnect;

// The connections outside the page (docs/spec/web.md 6.2): check-web gives the case
// network.connect, network.resolve and network.fetch of the runner (crates/puy-testsuite/web/
// run.mjs, the section sockets), without network.loopback. network.connect connects every
// address (the loopback ones too) to the runner's TCP echo server over the streams of a Node
// socket, after it wrote the address and the port it was given, and network.resolve names
// echo.test. It refuses 192.0.2.1 and gives no streams for 192.0.2.2. Without the network inside
// the page, nothing listens, localhost is a name for network.resolve, and THTTPClient sends the
// URLs of localhost to network.fetch.

uses
  Puy.Net.HttpClient,
  Puy.Net.Sockets,
  Puy.Platform,
  System.SysUtils;

procedure Send(const Client: TTcpClient; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Client.WriteBuffer(Bytes, Length(Bytes));
end;

// Reads to the end, three bytes at a time (the pieces of the streams are larger)
function ReadToEnd(const Client: TTcpClient): string;
var
  Buffer: TBytes;
begin
  SetLength(Buffer, 3);
  Result := '';
  var N := Client.Read(Buffer, 0, Length(Buffer));
  while N > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, N);
    N := Client.Read(Buffer, 0, Length(Buffer));
  end;
end;

procedure Echo(const Host: string);
begin
  var Client := TTcpClient.Connect(Host, 7);
  WriteLn(Host, ': to ', Client.RemoteEndPoint.ToString, ' from ', Client.LocalEndPoint.ToString,
    ', no delay ', Client.NoDelay);
  Send(Client, 'hello' + #10);
  Client.ShutdownWrite;
  Write(ReadToEnd(Client));
  Client.Close;
end;

procedure Attempt(const What: string; const Action: TProc);
begin
  try
    Action;
    WriteLn(What, ': done');
  except
    on E: ESocketError do
      WriteLn(What, ': ', E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  WriteLn('network: ', TCapabilities.Network);
  Echo('192.0.2.10');
  Echo('echo.test');
  Echo('2001:db8::1');
  Echo('127.0.0.1');
  Attempt('refused',
    procedure
    begin
      TTcpClient.Connect('192.0.2.1', 7).Close;
    end);
  Attempt('no streams',
    procedure
    begin
      TTcpClient.Connect('192.0.2.2', 7).Close;
    end);
  var Names: TArray<string> := ['none.test', 'bad.test', 'localhost'];
  for var Name in Names do
    Attempt('resolve ' + Name,
      procedure
      begin
        TDns.Resolve(Name);
      end);
  Attempt('listen',
    procedure
    begin
      TTcpListener.Listen(7000).Close;
    end);
  var Http := THTTPClient.Create;
  WriteLn('localhost over network.fetch: ', Http.Get('http://localhost:8080/x').ContentAsString);
end.
