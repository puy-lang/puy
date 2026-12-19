program ServeReceiver;

// The receiver of the network inside the page (docs/spec/web.md 3.7): the driver of check-web
// (crates/puy-testsuite/web/run.mjs, the section serve) sends requests with run.network.fetch to
// the server on port 8080, which runs on the queue of the port, and sees the status, the headers and
// the pieces of the bodies, server-sent events, the 501 of an Upgrade, the 503 of a port without a
// server and of the requests after Shutdown, and the end of an open stream at the shutdown. It
// then posts what it saw to the server on port 8090, which writes it.

uses
  Puy.Isolates,
  Puy.Net.EventStream,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

var
  StopMain, Reported: TChannel<Boolean>;

procedure Echo(Ws: TWebSocket);
begin
  Ws.Close;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/echo' then
  begin
    var Text := Request.Method + ' ' + Request.Target + ' query=' + Request.Query + ' remote=' +
      Request.RemoteEndPoint.ToString + ' tls=' + BoolToStr(Request.IsTls, True);
    Text := Text + ' host=' + Request.Headers.Value('Host') + ' x-test=' +
      Request.Headers.Value('X-Test');
    Exit(THttpServerResponse.Text(Text + ' body=' + Request.ContentAsString)
      .WithHeader('X-Answer', 'é'));
  end;
  if Request.Path = '/pieces' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('one'), 3);
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('two'), 3);
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('three'), 5);
      end,
      'text/plain'));
  if Request.Path = '/events' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        for var I := 1 to 2 do
          Writer.Send('tick ' + IntToStr(I), 'tick', IntToStr(I));
      end));
  if Request.Path = '/slow' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        Writer.Send('first');
        // Canceled by the shutdown of the server
        Sleep(100000);
        Writer.Send('never');
      end));
  if Request.Path = '/ws' then
    Exit(TWebSocket.Accept(Request, Echo));
  if Request.Path = '/empty' then
    Exit(THttpServerResponse.Empty);
  if Request.Path = '/stop' then
  begin
    StopMain.Send(True);
    Exit(THttpServerResponse.Text('stopping'));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function Report(const Request: THttpServerRequest): THttpServerResponse;
begin
  Write(Request.ContentAsString);
  Reported.Send(True);
  Result := THttpServerResponse.Empty;
end;

begin
  StopMain := TChannel<Boolean>.Create(1);
  Reported := TChannel<Boolean>.Create(1);
  var Server := THttpServer.Create(Handle);
  Server.Listen(8080);
  // The Upgrade of the receiver is reported and answered 501
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError ', Request.Path, ': ', E.ClassName, ': ', E.Message);
    end;
  var Reporter := THttpServer.Create(Report);
  Reporter.Listen(8090);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Reporting := TTask.Future(
    procedure
    begin
      Reporter.Run;
    end);
  StopMain.Receive;
  Server.Shutdown;
  Running.Wait;
  Reported.Receive;
  Reporter.Shutdown;
  Reporting.Wait;
  WriteLn('servers stopped');
end.
