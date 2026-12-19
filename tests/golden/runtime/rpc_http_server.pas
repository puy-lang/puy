// puy-test: clock=0, random-sequence=12345
program RpcHttpServer;

// The HTTP entry of Puy.IO.Rpc (docs/spec/stdlib/Puy.IO.Rpc/Http.md 4.1, 5): the requests it
// refuses at the HTTP level, 200 with the answer of a request and 204 for a notification, the
// identity Authorize gives in the handler's context, MethodNotFound for the reserved names other
// than rpc.poll, no stack trace by default, the exceptions of Authorize and of the queue going to
// the server, and the checks of Create. The requests go through THttpServer.ServeConnection
// with no socket.

uses
  System.SysUtils, System.Classes, System.Math, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Net.HttpRpc, Puy.IO.Rpc, Puy.Cbor,
  Puy.Serialization;

type
  // A client in memory: reads return the given bytes, and the bytes written are kept.
  TPeerStream = class(TStream)
  public
    Input: TBytesStream;
    Output: TBytesStream;
    constructor Create(const Bytes: TBytes);
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

  // A queue whose Take raises the exception made by Fail.
  TFailingQueue = class(TRefObject, IRpcEventQueue)
  public
    Fail: TFunc<Exception>;
    function Take(
      const Identity, ClientId: string;
      After: UInt64;
      MaxCount: Integer
    ): TRpcEventBatch;
    function Push(const Identity, ClientId, Method: string; const Body: TBytes): Boolean;
    function Clients(const Identity: string): TArray<string>;
    procedure Remove(const Identity, ClientId: string);
  end;

  TPair = record
    A: Integer;
    B: Integer;
  end;

  [SerialOmitDefault]
  TPoll = record
    [SerialName('after')]
    After: UInt64;
  end;

constructor TPeerStream.Create(const Bytes: TBytes);
begin
  inherited Create;
  Input := TBytesStream.Create(Bytes);
  Output := TBytesStream.Create;
end;

function TPeerStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Input.Read(Buffer, Offset, Count);
end;

function TPeerStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := Output.Write(Buffer, Offset, Count);
end;

function TPeerStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

function TFailingQueue.Take(
  const Identity, ClientId: string;
  After: UInt64;
  MaxCount: Integer
): TRpcEventBatch;
begin
  raise Fail();
end;

function TFailingQueue.Push(const Identity, ClientId, Method: string; const Body: TBytes): Boolean;
begin
  Result := False;
end;

function TFailingQueue.Clients(const Identity: string): TArray<string>;
begin
  Result := nil;
end;

procedure TFailingQueue.Remove(const Identity, ClientId: string);
begin
end;

function Utf8(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Hex(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
  begin
    if Result <> '' then
      Result := Result + ' ';
    Result := Result + IntToHex(B, 2);
  end;
end;

function Envelope(Kind: Integer; const Method: string; const Body: TBytes): TBytes;
begin
  var Env := Default(TRpcEnvelope);
  Env.Kind := Kind;
  Env.Method := Method;
  Env.Body := Body;
  Result := TCbor.Serialize<TRpcEnvelope>(Env);
end;

function Pair(A, B: Integer): TBytes;
begin
  var P := Default(TPair);
  P.A := A;
  P.B := B;
  Result := TCbor.Serialize<TPair>(P);
end;

function PollBody(After: UInt64): TBytes;
begin
  var P := Default(TPoll);
  P.After := After;
  Result := TCbor.Serialize<TPoll>(P);
end;

// Shows the answer: the status, the headers that matter here, and the body (an envelope
// decoded, or else the text).
procedure ShowResponse(const Bytes: TBytes);
begin
  var Text := TEncoding.UTF8.GetString(Bytes);
  var HeadEnd := Pos(#13#10#13#10, Text);
  var Lines := Copy(Text, 1, HeadEnd - 1).Split([#13#10]);
  var Body := Copy(Bytes, HeadEnd + 3, Length(Bytes));
  var Status := Lines[0].Split([' '])[1];
  var Line := '  ' + Status;
  var IsCbor := False;
  for var I := 1 to High(Lines) do
  begin
    var Name := Lines[I].Split([':'])[0];
    if SameText(Name, 'Allow') or SameText(Name, 'Retry-After') or
        SameText(Name, 'Content-Type') then
      Line := Line + ' [' + Lines[I] + ']';
    if SameText(Lines[I], 'Content-Type: application/cbor') then
      IsCbor := True;
  end;
  WriteLn(Line);
  if Length(Body) = 0 then
    Exit;
  if not IsCbor then
  begin
    WriteLn('  body: ', TEncoding.UTF8.GetString(Body));
    Exit;
  end;
  var Env := TCbor.Deserialize<TRpcEnvelope>(Body);
  Write('  kind ', Env.Kind, ' id ', Env.Id);
  // A text string is shown as text
  if (Env.Kind = 3) and (Length(Env.Body) > 0) and (Env.Body[0] >= $60) and
      (Env.Body[0] <= $7B) then
    Write(' body ''', TCbor.Deserialize<string>(Env.Body), '''')
  else if Env.Kind = 3 then
    Write(' body ', Hex(Env.Body))
  else
    Write(' error [', Env.Error, '] class [', Env.RemoteClass, '] trace ', Env.Trace <> '',
      ' message ', Env.Message);
  WriteLn;
end;

// POSTs (or sends with Method) Body with the header lines Headers to Server.
procedure Send(
  const Server: THttpServer;
  const Method, Headers: string;
  const Body: TBytes
);
begin
  var Head := Method + ' /rpc HTTP/1.0'#13#10 + Headers + 'Content-Length: ' +
    IntToStr(Length(Body)) + #13#10#13#10;
  var Stream := TPeerStream.Create(Utf8(Head) + Body);
  Server.ServeConnection(Stream, Default(TIPEndPoint));
  ShowResponse(Copy(Stream.Output.Bytes, 0, Stream.Output.Size));
end;

const
  Cbor = 'Content-Type: application/cbor'#13#10;

procedure Post(const Server: THttpServer; const Body: TBytes; const Headers: string = '');
begin
  Send(Server, 'POST', Cbor + Headers, Body);
end;

function NewServer(const Rpc: TRpcHttpServer): THttpServer;
begin
  Result := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := Rpc.Handle(Request);
    end
  );
  Result.OnError :=
      procedure(Request: THttpServerRequest; E: Exception)
      begin
        WriteLn('  the server got ', E.ClassName, ': ', E.Message);
      end;
end;

procedure Expect(const Name: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(Name, ': no exception');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Handlers := TRpcHandlers.Create;
  Handlers.Register<TPair, Integer>('math.add',
    function(P: TPair): Integer
    begin
      Result := P.A + P.B;
    end);
  Handlers.Register<TPair, string>('who',
    function(Context: TRpcContext; P: TPair): string
    begin
      Result := Context.Method + ' by [' + Context.Identity + '] client [' +
        Context.Peer.ClientId + ']';
    end);
  Handlers.Register<TPair, Integer>('fail',
    function(P: TPair): Integer
    begin
      raise EInvalidOperation.Create('it went wrong');
    end);
  Handlers.Register<string, Integer>('log',
    function(S: string): Integer
    begin
      WriteLn('  log: ', S);
      Result := 0;
    end);

  var Options := TRpcHttpServerOptions.Default;
  WriteLn('-- the defaults');
  WriteLn('MaxBatchEvents ', Options.MaxBatchEvents, ', MaxRequestSize ', Options.MaxRequestSize,
    ', SendStackTraces ', Options.SendStackTraces, ', Authorize ', Assigned(Options.Authorize),
    ', Queue ', Options.Queue <> nil);
  var Rpc := TRpcHttpServer.Create(Handlers);
  WriteLn('a queue is made: ', Rpc.Queue <> nil, ', the handlers: ', Rpc.Handlers = Handlers);
  var Server := NewServer(Rpc);

  WriteLn('-- a request and a notification');
  Post(Server, Envelope(1, 'math.add', Pair(2, 3)));
  Post(Server, Envelope(2, 'log', TCbor.Serialize<string>('noted')));
  // The number of the envelope is not read, and the answer has none
  var Numbered := Default(TRpcEnvelope);
  Numbered.Kind := 1;
  Numbered.Id := 7;
  Numbered.Method := 'math.add';
  Numbered.Body := Pair(1, 1);
  Post(Server, TCbor.Serialize<TRpcEnvelope>(Numbered));
  // The media type with parameters and in another case
  Send(Server, 'POST', 'Content-Type: Application/CBOR; x=1'#13#10, Envelope(1, 'math.add',
    Pair(4, 5)));

  WriteLn('-- errors in the answer');
  Post(Server, Envelope(1, 'missing', Pair(0, 0)));
  Post(Server, Envelope(1, 'rpc.authenticate', TCbor.Serialize<string>('token')));
  Post(Server, Envelope(1, 'rpc.other', nil));
  Post(Server, Envelope(1, 'math.add', TCbor.Serialize<string>('x')));
  // No stack trace by default
  Post(Server, Envelope(1, 'fail', Pair(0, 0)));
  // A notification gets 204 even when the name is unknown or the handler fails
  Post(Server, Envelope(2, 'missing', nil));
  Post(Server, Envelope(2, 'fail', Pair(0, 0)));

  WriteLn('-- refused at the HTTP level');
  Send(Server, 'GET', '', nil);
  Send(Server, 'PUT', Cbor, Envelope(1, 'math.add', Pair(1, 2)));
  Send(Server, 'POST', '', Envelope(1, 'math.add', Pair(1, 2)));
  Send(Server, 'POST', 'Content-Type: application/json'#13#10, Utf8('{}'));
  Send(Server, 'POST', 'Content-Type: application/cbor-seq'#13#10, Envelope(1, 'math.add',
    Pair(1, 2)));
  Post(Server, Utf8('not cbor'));
  Post(Server, Envelope(3, 'math.add', nil));
  Post(Server, Envelope(5, 'math.add', nil));

  WriteLn('-- MaxRequestSize');
  var Small := TRpcHttpServerOptions.Default;
  var Added := Envelope(1, 'math.add', Pair(1, 2));
  Small.MaxRequestSize := Length(Added);
  var SmallServer := NewServer(TRpcHttpServer.Create(Handlers, Small));
  Post(SmallServer, Added);
  Post(SmallServer, Added + [0]);

  WriteLn('-- Authorize');
  var Authorized := TRpcHttpServerOptions.Default;
  Authorized.Authorize :=
      function(const Request: THttpServerRequest; var Identity: string): Boolean
      begin
        var Token := Request.BearerToken;
        if Token = 'boom' then
          raise EArgumentException.Create('the check failed');
        Result := Token <> '';
        if Result then
          Identity := 'user-' + Token;
      end;
  Authorized.SendStackTraces := True;
  var AuthServer := NewServer(TRpcHttpServer.Create(Handlers, Authorized));
  Post(AuthServer, Envelope(1, 'who', Pair(0, 0)), 'Authorization: Bearer alice'#13#10);
  // Every request is checked, rpc.poll too
  Post(AuthServer, Envelope(1, 'who', Pair(0, 0)));
  Post(AuthServer, Envelope(1, 'rpc.poll', PollBody(0)));
  Post(AuthServer, Envelope(2, 'log', TCbor.Serialize<string>('not reached')));
  // A request that is not read is refused before Authorize
  Send(AuthServer, 'GET', '', nil);
  // The checks go in the order of the table: 415 before 413, 413 before 401, 401 before 400
  var SmallAuth := Authorized;
  SmallAuth.MaxRequestSize := 8;
  var SmallAuthServer := NewServer(TRpcHttpServer.Create(Handlers, SmallAuth));
  Send(SmallAuthServer, 'POST', 'Content-Type: application/json'#13#10, Utf8('{"a": 1, "b": 2}'));
  Post(SmallAuthServer, Envelope(1, 'math.add', Pair(1, 2)));
  Post(AuthServer, Utf8('not cbor'));
  // Authorize's exception goes to the server
  Post(AuthServer, Envelope(1, 'who', Pair(0, 0)), 'Authorization: Bearer boom'#13#10);
  // SendStackTraces: the trace is not empty
  Post(AuthServer, Envelope(1, 'fail', Pair(0, 0)), 'Authorization: Bearer bob'#13#10);

  WriteLn('-- the queue');
  // ERpcQueueFull of Take is 503 with Retry-After
  var Full := TRpcHttpServerOptions.Default;
  var Limits := TRpcEventQueueOptions.Default;
  Limits.MaxClients := 1;
  Full.Queue := TRpcMemoryEventQueue.Create(Limits);
  var FullServer := NewServer(TRpcHttpServer.Create(Handlers, Full));
  Post(FullServer, Envelope(1, 'rpc.poll', PollBody(0)));
  Post(FullServer, Envelope(1, 'rpc.poll', PollBody(0)));
  // Another exception of the queue goes to the server
  var Failing := TFailingQueue.Create;
  Failing.Fail :=
      function: Exception
      begin
        Result := EInOutError.Create('the store is down');
      end;
  var Broken := TRpcHttpServerOptions.Default;
  Broken.Queue := Failing;
  Post(NewServer(TRpcHttpServer.Create(Handlers, Broken)), Envelope(1, 'rpc.poll', PollBody(0)));
  Failing.Fail :=
      function: Exception
      begin
        Result := ERpcQueueFull.Create('no room in the store');
      end;
  Post(NewServer(TRpcHttpServer.Create(Handlers, Broken)), Envelope(1, 'rpc.poll', PollBody(0)));

  WriteLn('-- Create and Handle');
  Expect('nil handlers',
    procedure
    begin
      TRpcHttpServer.Create(nil);
    end);
  var Bad := TRpcHttpServerOptions.Default;
  Bad.MaxBatchEvents := 0;
  Expect('MaxBatchEvents 0',
    procedure
    begin
      TRpcHttpServer.Create(Handlers, Bad);
    end);
  Bad := TRpcHttpServerOptions.Default;
  Bad.MaxRequestSize := -1;
  Expect('MaxRequestSize -1',
    procedure
    begin
      TRpcHttpServer.Create(Handlers, Bad);
    end);
  Bad.MaxBatchEvents := 0;
  Expect('both',
    procedure
    begin
      TRpcHttpServer.Create(nil, Bad);
    end);
  Expect('nil request',
    procedure
    begin
      Rpc.Handle(nil);
    end);
end.
