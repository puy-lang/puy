// puy-test: test-net, test-ext, clock=1795178096000000000, random=12345
program HttpServerReceiverReject;

// The requests of a receiver meet the same refusals as those of a connection (README.md 3.3,
// 4.3): the limits of the head with the texts of the reader, a malformed head, CONNECT, a target
// the server does not take, an expectation other than 100-continue, a body above MaxBodySize
// (by its Content-Length, and as it is read), and a body read that takes longer than ReadTimeout.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Tasks, TestExt.Receiver;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  Result := THttpServerResponse.Text('read ' + IntToStr(Length(Request.ContentAsBytes)));
end;

procedure Send(
  const Note, Method, Target: string;
  const Names, Values, Pieces: TArray<string>
);
begin
  var Exchange := TestExt.Receiver.Send(8080, Method, Target, 'example.test', Names, Values,
    Pieces);
  var Body := '';
  var Piece := Exchange.ReadPiece;
  while Piece <> '' do
  begin
    Body := Body + Piece;
    Piece := Exchange.ReadPiece;
  end;
  WriteLn(Note, ': ', Exchange.Status, ' ', Body);
end;

begin
  TestExt.Receiver.Install;
  var Options := THttpServerOptions.Default;
  Options.Limits.MaxStartLine := 64;
  Options.Limits.MaxHeaderLine := 64;
  Options.Limits.MaxHeaderCount := 3;
  Options.Limits.MaxBodySize := 8;
  Options.ReadTimeout := 500;
  var Server := THttpServer.Create(Handle, Options);
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError ', E.ClassName, ': ', E.Message);
    end;
  Server.Listen(TIPEndPoint.Parse('[::]:8080'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  TestExt.Receiver.WaitOpen(8080);

  Send('within the limits', 'POST', '/a', ['A', 'B'], ['1', '2'], ['12345678']);
  Send('long request line', 'GET', '/' + StringOfChar('x', 64), [], [], []);
  Send('long header line', 'GET', '/a', ['X-Long'], [StringOfChar('y', 64)], []);
  Send('too many headers', 'GET', '/a', ['A', 'B', 'C'], ['1', '2', '3'], []);
  Send('control character', 'GET', '/a', ['X-Bad'], ['a'#1'b'], []);
  // A line break cannot add a header
  Send('line break in a value', 'GET', '/a', ['X-Bad'], ['a'#13#10'X-Injected: 1'], []);
  Send('colon in a name', 'GET', '/a', ['X-Bad:X-Injected'], ['1'], []);
  Send('line break in a name', 'GET', '/a', ['X-Bad'#10'X-Injected'], ['1'], []);
  Send('line break in the target', 'GET', '/a HTTP/1.1'#13#10'X-Injected: 1', [], [], []);
  Send('two Host headers', 'GET', '/a', ['Host', 'Host'], ['a', 'b'], []);
  Send('malformed method', 'GE T', '/a', [], [], []);
  Send('CONNECT', 'CONNECT', '/a', [], [], []);
  // The checks of the head come before the framing of the body, as on a connection
  Send('CONNECT with a large body', 'CONNECT', '/a', ['Content-Length'], ['9'], []);
  Send('relative target', 'GET', 'relative', [], [], []);
  Send('bad escape', 'GET', '/%zz', [], [], []);
  Send('expectation', 'GET', '/a', ['Expect'], ['something'], []);
  Send('Content-Length above the limit', 'POST', '/a', ['Content-Length'], ['9'], ['123456789']);
  Send('invalid Content-Length', 'POST', '/a', ['Content-Length'], ['x'], []);
  Send('body above the limit', 'POST', '/a', [], [], ['12345', '6789']);
  Send('body that stops coming', 'POST', '/a', [], [], ['12', '!hang']);
  Server.Shutdown;
  Running.Wait;
end.
