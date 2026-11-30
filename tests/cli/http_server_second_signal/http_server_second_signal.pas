program HttpServerSecondSignal;

// A signal during shutdown cancels a blocked handler even with an unlimited grace. The
// watcher handles that signal whether a previous signal or Shutdown started the drain.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Net.HttpServer, Puy.Isolates, Puy.Process, Puy.Tasks;

procedure Interrupt(FromSignal: Boolean);
begin
  var Entered := TChannel<Boolean>.Create(1);
  var Options := THttpServerOptions.Default;
  Options.ShutdownTimeout := -1;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Entered.Send(True);
      try
        Sleep(60000);
      except
        on E: ECanceledError do
        begin
          WriteLn('handler: ', E.ClassName);
          raise;
        end;
      end;
      Result := THttpServerResponse.Text('finished');
    end, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var EndPoint := Server.LocalEndPoints[0];
  var Sender := TTask.Future(
    procedure
    begin
      var Client := TTcpClient.Connect(EndPoint);
      Client.WriteText('GET / HTTP/1.1'#13#10'Host: localhost'#13#10#13#10);
      Entered.Receive;
      if FromSignal then
        TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status
      else
        Server.Shutdown;
      TTask.Select([TTask.After(100)]);
      TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
    end);
  Server.Run;
  Sender.Wait;
  WriteLn('returned');
end;

begin
  WriteLn('signal then signal');
  Interrupt(True);
  WriteLn('shutdown then signal');
  Interrupt(False);
end.
