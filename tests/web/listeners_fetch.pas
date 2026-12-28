program ListenersFetch;

// The requests of the page (run.network.fetch) reach the servers of the children
// (docs/spec/web.md 4.9): two children serve the listener of the parent, in turn. The driver of
// the runner (listeners_fetch of run.mjs) asks after the line "ready", and ends the program with
// SIGTERM.

uses
  Puy.Net.Http,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Process,
  Puy.Signals,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

procedure RunChild(const Name: string);
begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      if Request.Path = '/stream' then
        Result := THttpServerResponse.Writer(
          procedure(Output: TStream)
          begin
            for var I := 1 to 3 do
            begin
              var Bytes := TEncoding.UTF8.GetBytes(Format('part %d%s', [I, sLineBreak]));
              Output.WriteBuffer(Bytes, 0, Length(Bytes));
            end;
            // Killed while it waits
            Sleep(60000);
          end,
          'text/plain'
        )
      else if Request.Path = '/wait' then
      begin
        Sleep(60000);
        Result := THttpServerResponse.Text('late');
      end
      else
        Result := THttpServerResponse.Text(
          Format(
            '%s %s: %d of %s',
            [Name, Request.Method, Length(Request.ContentAsBytes), Request.Path]
          )
        );
    end
  );
  Server.Listen(TTcpListener.PassedListeners[0]);
  Server.Run;
end;

begin
  if ParamCount > 0 then
  begin
    RunChild(ParamStr(1));
    Exit;
  end;
  var Listener := TTcpListener.Listen(8080);
  var Children: TArray<TChildProcess> := nil;
  var Names: TArray<string> := ['one', 'two'];
  for var Name in Names do
    Children := Children + [TCommand.CreateSelf.Arg(Name).PassListener(Listener).Spawn];
  WriteLn('ready');
  var Watch := TSignals.Watch([TSignal.sigTerm]);
  Watch.Receive;
  for var Child in Children do
  begin
    Child.Terminate;
    WriteLn(Child.Wait.ToString);
  end;
end.
