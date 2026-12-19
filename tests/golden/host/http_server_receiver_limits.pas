// puy-test: test-net, test-ext, clock=1795178096000000000, random=12345
program HttpServerReceiverLimits;

// The requests of a receiver count toward MaxConnections once they arrive (README.md 3.3; the
// acceptor of the listener holds a slot while it waits), and a receiver that fails stops taking
// requests with a warning while Run goes on.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Isolates, Puy.Tasks, TestExt.Receiver;

var
  Entered: TChannel<string>;
  Proceed: TChannel<Boolean>;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  Entered.Send(Request.Path);
  Proceed.Receive;
  Result := THttpServerResponse.Text('done ' + Request.Path);
end;

function Body(const Exchange: TTestExchange): string;
begin
  Result := '';
  var Piece := Exchange.ReadPiece;
  while Piece <> '' do
  begin
    Result := Result + Piece;
    Piece := Exchange.ReadPiece;
  end;
end;

begin
  Entered := TChannel<string>.Create(0);
  Proceed := TChannel<Boolean>.Create(0);
  TestExt.Receiver.Install;
  var Options := THttpServerOptions.Default;
  Options.MaxConnections := 2;
  var Server := THttpServer.Create(Handle, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:8080'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  TestExt.Receiver.WaitOpen(8080);

  var First := TestExt.Receiver.Send(8080, 'GET', '/first', 'a', [], [], []);
  WriteLn('entered ', Entered.Receive);
  var Second := TestExt.Receiver.Send(8080, 'GET', '/second', 'a', [], [], []);
  // The acceptor of the listener and the first request hold the two slots: the second waits
  // until the first is answered
  case TTask.Select([Entered.Receiving, TTask.After(1000)]) of
    0: WriteLn('second entered early: ', Entered.Receiving.Value);
    1: WriteLn('second waits for a slot');
  end;
  Proceed.Send(True);
  WriteLn('first: ', First.Status, ' ', Body(First));
  WriteLn('entered ', Entered.Receive);
  Proceed.Send(True);
  WriteLn('second: ', Second.Status, ' ', Body(Second));

  // A failing receiver ends its queue; the receiver then answers by itself
  TestExt.Receiver.FailQueue(8080);
  var Late := TestExt.Receiver.Send(8080, 'GET', '/late', 'a', [], [], []);
  WriteLn('late: ', Late.Status, ' ', Body(Late));
  Server.Shutdown;
  Running.Wait;
  WriteLn('run returned');
end.
