// puy-test: test-net, test-ext, clock=1795178096000000000, random=12345
program HttpServerReceiver;

// THttpServer.Run takes the requests of the receiver of a listener (README.md 3.3): the request
// as the handler sees it, each kind of response as a status, headers and pieces of the body,
// HEAD and 204, OnResponse, the 501 of an Upgrade, a refusal of HEAD without a body, a body
// shorter than its Content-Length, a failed request body, a client that leaves, and the
// receiver's own 503 for a port no server takes.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer, Puy.Isolates,
  Puy.Tasks, TestExt.Receiver;

type
  // Says it holds 10 bytes and gives 3.
  TShortStream = class(TStream)
  private
    FGiven: Boolean;
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

function TShortStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
  if FGiven then
    Exit;
  FGiven := True;
  Buffer[Offset] := Ord('a');
  Buffer[Offset + 1] := Ord('b');
  Buffer[Offset + 2] := Ord('c');
  Result := 3;
end;

function TShortStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('read-only');
end;

function TShortStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  Result := 0;
  if Origin = TSeekOrigin.soEnd then
    Result := 10;
end;

var
  Proceed: TChannel<Boolean>;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/echo' then
  begin
    var Text := Request.Method + ' ' + Request.Target + ' path=' + Request.Path + ' query=' +
      Request.Query + ' version=' + IntToStr(Ord(Request.Version));
    for var Header in Request.Headers do
      Text := Text + '\n' + Header.Name + ': ' + Header.Value;
    Text := Text + '\nremote=' + Request.RemoteEndPoint.ToString + ' local=' +
      Request.LocalEndPoint.ToString + ' tls=' + BoolToStr(Request.IsTls, True);
    Exit(THttpServerResponse.Text(Text + '\nbody=' + Request.ContentAsString));
  end;
  if Request.Path = '/writer' then
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('one'), 3);
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('two'), 3);
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('three'), 5);
      end,
      'text/plain'));
  if Request.Path = '/stream' then
    Exit(THttpServerResponse.Stream(TBytesStream.Create(TEncoding.UTF8.GetBytes('streamed')),
      'application/octet-stream'));
  if Request.Path = '/short' then
    Exit(THttpServerResponse.Stream(TShortStream.Create, 'text/plain'));
  if Request.Path = '/empty' then
    Exit(THttpServerResponse.Empty);
  if Request.Path = '/redirect' then
    Exit(THttpServerResponse.Redirect('/echo'));
  if Request.Path = '/headers' then
    Exit(THttpServerResponse.Text('h').WithHeader('Connection', 'close')
      .WithHeader('X-Kept', 'yes'));
  if Request.Path = '/upgrade' then
    Exit(THttpServerResponse.Upgrade('chat',
      procedure(Connection: THttpUpgradedConnection)
      begin
        WriteLn('upgraded (not expected)');
      end));
  if Request.Path = '/fail' then
    raise EInvalidOperation.Create('the handler failed');
  if Request.Path = '/slow' then
  begin
    Exit(THttpServerResponse.Writer(
      procedure(Body: TStream)
      begin
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('first'), 5);
        Proceed.Receive;
        Body.WriteBuffer(TEncoding.UTF8.GetBytes('second'), 6);
      end,
      'text/plain'));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

procedure Show(const Exchange: TTestExchange);
begin
  WriteLn('status ', Exchange.Status);
  for var Line in Exchange.Headers do
    WriteLn('  ', Line);
  var Pieces := '';
  var Piece := Exchange.ReadPiece;
  while Piece <> '' do
  begin
    Pieces := Pieces + '[' + Piece + ']';
    Piece := Exchange.ReadPiece;
  end;
  WriteLn('  body ', Pieces, ' ', Exchange.Outcome);
end;

procedure Send(
  Port: Integer;
  const Method, Target: string;
  const Names, Values, Pieces: TArray<string>
);
begin
  WriteLn('-- ', Method, ' ', Target);
  Show(TestExt.Receiver.Send(Port, Method, Target, 'example.test:8080', Names, Values, Pieces));
end;

begin
  Proceed := TChannel<Boolean>.Create(0);
  TestExt.Receiver.Install;
  var Server := THttpServer.Create(Handle);
  Server.OnResponse :=
    procedure(Request: THttpServerRequest; Info: THttpServerResponseInfo)
    begin
      WriteLn('  OnResponse ', Request.Method, ' ', Request.Path, ' ', Info.Status, ' ',
        Info.BodyBytes);
    end;
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('  OnError ', Request.Path, ' ', E.ClassName, ': ', E.Message);
    end;
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:8080'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  TestExt.Receiver.WaitOpen(8080);

  // The request as the handler sees it: Host comes from the authority, the body from its pieces
  Send(8080, 'POST', '/echo?a=1&b=%20', ['Content-Type', 'X-Twice', 'X-Twice'],
    ['text/plain', '1', '2'], ['hel', 'lo']);
  // A Host header of the request stays as it is
  Send(8080, 'GET', '/echo', ['Host', 'other.test'], ['other.test'], []);
  Send(8080, 'GET', 'http://example.test/echo?x', [], [], []);
  // The pieces of the body as the handler writes them
  Send(8080, 'GET', '/writer', [], [], []);
  Send(8080, 'GET', '/stream', [], [], []);
  Send(8080, 'HEAD', '/stream', [], [], []);
  Send(8080, 'GET', '/empty', [], [], []);
  Send(8080, 'GET', '/redirect', [], [], []);
  // Connection of the handler does not reach the receiver
  Send(8080, 'GET', '/headers', [], [], []);
  // An Expect: 100-continue has nothing to wait for
  Send(8080, 'PUT', '/echo', ['Expect', 'Content-Length'], ['100-continue', '4'], ['data']);
  // A request of the receiver cannot be upgraded
  Send(8080, 'GET', '/upgrade', ['Connection', 'Upgrade'], ['Upgrade', 'chat'], []);
  Send(8080, 'GET', '/fail', [], [], []);
  // A refusal of HEAD has its length but no body
  Send(8080, 'HEAD', '/echo', ['Expect'], ['something'], []);
  // A body shorter than its Content-Length fails as on a connection: the body is cut short
  Send(8080, 'GET', '/short', [], [], []);
  // A body the client stops sending: no answer
  Send(8080, 'POST', '/echo', [], [], ['par', '!fail']);

  // A client that leaves halfway: the rest of the body is not sent
  WriteLn('-- GET /slow (the client leaves)');
  var Slow := TestExt.Receiver.Send(8080, 'GET', '/slow', 'example.test', [], [], []);
  WriteLn('status ', Slow.Status);
  WriteLn('  piece ', Slow.ReadPiece);
  Slow.Leave;
  Proceed.Send(True);
  WriteLn('  piece [', Slow.ReadPiece, '] ', Slow.Outcome);

  Server.Shutdown;
  Running.Wait;
  WriteLn('-- after Run');
  // The port has no server: the receiver answers itself
  Show(TestExt.Receiver.Send(8080, 'GET', '/echo', 'example.test', [], [], []));
end.
