program SocketsListeners;

// JavaScript connects to the listeners of the page with run.network.connect, and
// network.onListeners is told the listeners (docs/spec/web.md 4.10, 6.2): check-web gives the case
// network.loopback and onListeners. The driver of the runner (crates/puy-testsuite/web/run.mjs,
// the section sockets) waits until the HTTP server runs, writes a line on a connection to the TCP
// listener, reads the answer, sends a request to the server with run.network.fetch, and is
// refused a port without a listener. It then writes what it saw on a second connection, and
// checks the listeners it was told once the program ended.

uses
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Tasks,
  System.SysUtils;

procedure Send(const Client: TTcpClient; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Client.WriteBuffer(Bytes, Length(Bytes));
end;

function ReadToEnd(const Client: TTcpClient): string;
var
  Buffer: TBytes;
begin
  SetLength(Buffer, 1024);
  Result := '';
  var N := Client.Read(Buffer, 0, Length(Buffer));
  while N > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, N);
    N := Client.Read(Buffer, 0, Length(Buffer));
  end;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  Result := THttpServerResponse.Text('served ' + Request.Path);
end;

begin
  var Plain := TTcpListener.Listen(7100);
  Sleep(50);
  var Server := THttpServer.Create(Handle);
  Server.Listen(8080);
  Sleep(50);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Conn := Plain.Accept;
  WriteLn('accepted from ', Conn.RemoteEndPoint.ToString, ' at ', Conn.LocalEndPoint.ToString);
  var Line := ReadToEnd(Conn);
  WriteLn('read: ', Line);
  Send(Conn, 'answer to ' + Line);
  Conn.Close;
  var Report := Plain.Accept;
  Write(ReadToEnd(Report));
  Report.Close;
  Server.Shutdown;
  Running.Wait;
  Sleep(50);
  Plain.Close;
  Sleep(50);
  WriteLn('end');
end.
