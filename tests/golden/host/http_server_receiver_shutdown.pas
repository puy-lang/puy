// puy-test: test-net, test-ext, clock=1795178096000000000, random=12345
program HttpServerReceiverShutdown;

// The event streams and the shutdown of the requests of a receiver (README.md 3.1, 3.3, 6.2):
// the events arrive as pieces in order, a client that leaves cancels its stream, and Shutdown
// closes the queue (the receiver answers later requests itself) while the requests being served
// are answered and the event streams end with their last event.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.EventStream,
  Puy.Net.HttpServer, Puy.Isolates, Puy.Tasks, TestExt.Receiver;

var
  Entered: TChannel<string>;
  Proceed: TChannel<Boolean>;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/events' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        Writer.Send('one');
        Writer.Send('two', 'tick');
      end));
  if Request.Path = '/endless' then
    Exit(THttpServerResponse.EventStream(
      procedure(Writer: TEventStreamWriter)
      begin
        try
          Writer.Send('start');
          Entered.Send(Request.Query);
          while True do
            Sleep(1000);
        finally
          WriteLn('  stream ', Request.Query, ' canceled');
          try
            Writer.Send('bye');
          except
            on E: Exception do
              WriteLn('  last event of ', Request.Query, ': ', E.ClassName);
          end;
        end;
      end));
  if Request.Path = '/slow' then
  begin
    Entered.Send('slow');
    Proceed.Receive;
    Exit(THttpServerResponse.Text('answered after the shutdown began'));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

procedure ReadAll(const Note: string; const Exchange: TTestExchange);
begin
  var Pieces := '';
  var Piece := Exchange.ReadPiece;
  while Piece <> '' do
  begin
    Pieces := Pieces + '[' + Piece.Replace(#10, '\n') + ']';
    Piece := Exchange.ReadPiece;
  end;
  WriteLn(Note, ': ', Pieces, ' ', Exchange.Outcome);
end;

function Send(const Target: string): TTestExchange;
begin
  Result := TestExt.Receiver.Send(8080, 'GET', Target, 'example.test', [], [], []);
end;

begin
  Entered := TChannel<string>.Create(0);
  Proceed := TChannel<Boolean>.Create(0);
  TestExt.Receiver.Install;
  var Options := THttpServerOptions.Default;
  Options.EventStreamHeartbeat := 0;
  Options.ShutdownTimeout := -1;
  var Server := THttpServer.Create(Handle, Options);
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      WriteLn('  OnResponse ', Request.Target, ' ', Info.Status, ' ', Info.BodyBytes);
    end;
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:8080'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  TestExt.Receiver.WaitOpen(8080);

  var Events := Send('/events');
  WriteLn('events: ', Events.Status);
  for var Line in Events.Headers do
    WriteLn('  ', Line);
  ReadAll('events', Events);

  // The client leaves: its stream is canceled
  var Left := Send('/endless?left');
  WriteLn('left: ', Left.Status, ' ', Entered.Receive);
  WriteLn('  piece ', Left.ReadPiece.Replace(#10, '\n'));
  Left.Leave;
  ReadAll('left', Left);

  // A shutdown with a request being served and a stream being sent
  var Slow := Send('/slow');
  WriteLn('entered ', Entered.Receive);
  var Stream := Send('/endless?stream');
  WriteLn('entered ', Entered.Receive);
  Server.Shutdown;
  WriteLn('shutdown returned');
  ReadAll('stream', Stream);
  var Late := Send('/slow');
  WriteLn('late: ', Late.Status);
  ReadAll('late', Late);
  Proceed.Send(True);
  WriteLn('slow: ', Slow.Status);
  ReadAll('slow', Slow);
  Running.Wait;
  WriteLn('run returned');
end.
