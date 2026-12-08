// puy-test: test-net, clock=1795178096000000000, random=12345
program HttpServerShutdownTimeout;

// A finite or zero grace cancels a blocked handler, while an unlimited grace waits for it.
// Cancellation of the Run caller still propagates during the drain.
uses
  System.SysUtils, System.Classes, System.Diagnostics, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Isolates, Puy.Tasks;

procedure CheckTimeout(Limit: Integer; CancelCaller: Boolean);
begin
  var Options := THttpServerOptions.Default;
  Options.HandleSignals := False;
  Options.ShutdownTimeout := Limit;
  var Entered := TChannel<Boolean>.Create(1);
  var Proceed := TChannel<Boolean>.Create(1);
  var Errors := 0;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Entered.Send(True);
      try
        if Limit < 0 then
          Proceed.Receive
        else
          Sleep(60000);
      except
        on E: ECanceledError do
        begin
          WriteLn('handler: ', E.ClassName);
          raise;
        end;
      end;
      Result := THttpServerResponse.Text('done');
    end, Options);
  Server.OnError :=
    procedure(Request: THttpServerRequest; Error: Exception)
    begin
      Inc(Errors);
    end;
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Client := TTcpClient.Connect(Server.LocalEndPoints[0]);
  Client.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  Entered.Receive;
  var Watch := TStopwatch.StartNew;
  WriteLn('grace: ', Limit);
  Server.Shutdown;
  if CancelCaller then
    Running.Cancel
  else if Limit < 0 then
  begin
    TTask.Yield;
    WriteLn('still running: ', not Running.IsDone);
    Proceed.Send(True);
  end;
  try
    Running.Wait;
    WriteLn('Run returned');
  except
    on E: ECanceledError do
      WriteLn('Run: ', E.ClassName);
  end;
  if Limit = 0 then
    WriteLn('immediate: ', Watch.ElapsedMilliseconds = 0)
  else if Limit > 0 then
    WriteLn('grace elapsed: ', Watch.ElapsedMilliseconds >= Limit);
  var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  if Head <> nil then
  begin
    WriteLn('reply: ', Head.StatusCode, ' [', Head.Headers.Value('Connection'), ']');
    Reader.DiscardBody(Reader.OpenResponseBody(Head, 'GET'));
  end;
  WriteLn('closed: ', Reader.ReadResponseHead = nil, ', errors: ', Errors);
end;

begin
  CheckTimeout(200, False);
  CheckTimeout(0, False);
  CheckTimeout(-1, False);
  CheckTimeout(-1, True);
end.
