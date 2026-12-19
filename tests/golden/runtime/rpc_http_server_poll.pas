// puy-test: clock=0, random-sequence=12345
program RpcHttpServerPoll;

// rpc.poll and the sides of the HTTP clients (docs/spec/stdlib/Puy.IO.Rpc/Http.md 3.2, 5.3,
// 5.4): the first rpc.poll gives the client an ID, an unknown ID is given anew with missed, the
// answer holds at most MaxBatchEvents events with more when some are left, after confirms them;
// the context's Peer comes from Puy-Rpc-Client, Peer and Peers make the sides again, Notify
// queues and fails for an unknown client. The bytes of an answer are those of Http.md 5.4.

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Net.HttpRpc, Puy.IO.Rpc, Puy.Cbor, Puy.Serialization;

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

  // A queue that gives the client 00…01 and two events clock.tick (the example of Http.md 5.4).
  TExampleQueue = class(TRefObject, IRpcEventQueue)
  public
    function Take(
      const Identity, ClientId: string;
      After: UInt64;
      MaxCount: Integer
    ): TRpcEventBatch;
    function Push(const Identity, ClientId, Method: string; const Body: TBytes): Boolean;
    function Clients(const Identity: string): TArray<string>;
    procedure Remove(const Identity, ClientId: string);
  end;

  [SerialOmitDefault]
  TPoll = record
    [SerialName('after')]
    After: UInt64;
    [SerialName('wait')]
    Wait: Int64;
  end;

  // Another type for after, to send a value of the wrong type
  [SerialOmitDefault]
  TTextPoll = record
    [SerialName('after')]
    After: string;
  end;

  [SerialOmitDefault]
  TSignedPoll = record
    [SerialName('after')]
    After: Int64;
  end;

  [SerialOmitDefault]
  TPollEvent = record
    [SerialName('kind')]
    Kind: Integer;
    [SerialName('method')]
    Method: string;
    [SerialName('body')]
    Body: TBytes;
    [SerialName('seq')]
    Seq: UInt64;
  end;

  [SerialOmitDefault]
  TPollAnswer = record
    [SerialName('client')]
    Client: string;
    [SerialName('events')]
    Events: TArray<TPollEvent>;
    [SerialName('missed')]
    Missed: Boolean;
    [SerialName('more')]
    More: Boolean;
  end;

var
  // The client IDs seen, to show them as client 1, client 2, …
  Ids: TArray<string>;
  // The headers of the last answer, and its envelope
  LastStatus: string;
  LastEnvelope: TRpcEnvelope;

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

function TExampleQueue.Take(
  const Identity, ClientId: string;
  After: UInt64;
  MaxCount: Integer
): TRpcEventBatch;
begin
  Result := Default(TRpcEventBatch);
  Result.ClientId := StringOfChar('0', 31) + '1';
  SetLength(Result.Events, 2);
  for var I := 0 to 1 do
  begin
    Result.Events[I].Seq := I + 1;
    Result.Events[I].Method := 'clock.tick';
    Result.Events[I].Body := TCbor.Serialize<Integer>(I + 1);
  end;
end;

function TExampleQueue.Push(const Identity, ClientId, Method: string; const Body: TBytes): Boolean;
begin
  Result := False;
end;

function TExampleQueue.Clients(const Identity: string): TArray<string>;
begin
  Result := nil;
end;

procedure TExampleQueue.Remove(const Identity, ClientId: string);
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

// A client ID as client N (in the order they are first seen), '' as none.
function Named(const Id: string): string;
begin
  if Id = '' then
    Exit('none');
  for var I := 0 to High(Ids) do
    if Ids[I] = Id then
      Exit('client ' + IntToStr(I + 1));
  Ids := Ids + [Id];
  Result := 'client ' + IntToStr(Length(Ids));
end;

function Envelope(Kind: Integer; const Method: string; const Body: TBytes): TBytes;
begin
  var Env := Default(TRpcEnvelope);
  Env.Kind := Kind;
  Env.Method := Method;
  Env.Body := Body;
  Result := TCbor.Serialize<TRpcEnvelope>(Env);
end;

function PollBody(After: UInt64): TBytes;
begin
  var P := Default(TPoll);
  P.After := After;
  Result := TCbor.Serialize<TPoll>(P);
end;

// POSTs the envelope Body to Server with the header lines Headers, keeping the answer.
procedure Post(const Server: THttpServer; const Body: TBytes; const Headers: string = '');
begin
  var Head := 'POST /rpc HTTP/1.0'#13#10'Content-Type: application/cbor'#13#10 + Headers +
    'Content-Length: ' + IntToStr(Length(Body)) + #13#10#13#10;
  var Stream := TPeerStream.Create(Utf8(Head) + Body);
  Server.ServeConnection(Stream, Default(TIPEndPoint));
  var Bytes := Copy(Stream.Output.Bytes, 0, Stream.Output.Size);
  var Text := TEncoding.UTF8.GetString(Bytes);
  var HeadEnd := Pos(#13#10#13#10, Text);
  LastStatus := Copy(Text, 1, HeadEnd - 1).Split([#13#10])[0].Split([' '])[1];
  LastEnvelope := Default(TRpcEnvelope);
  if HeadEnd + 3 < Length(Bytes) then
    LastEnvelope := TCbor.Deserialize<TRpcEnvelope>(Copy(Bytes, HeadEnd + 3, Length(Bytes)));
end;

function ClientHeader(const Id: string): string;
begin
  Result := 'Puy-Rpc-Client: ' + Id + #13#10;
end;

// Sends rpc.poll and shows the answer; returns the client's ID.
function Poll(
  const Server: THttpServer;
  const Name: string;
  After: UInt64;
  const Headers: string = ''
): string;
begin
  Post(Server, Envelope(1, 'rpc.poll', PollBody(After)), Headers);
  Result := '';
  Write(Name, ': ', LastStatus);
  if LastEnvelope.Kind = 4 then
  begin
    WriteLn(' error [', LastEnvelope.Error, '] ', LastEnvelope.Message);
    Exit;
  end;
  var Answer := TCbor.Deserialize<TPollAnswer>(LastEnvelope.Body);
  Result := Answer.Client;
  Write(' ', Named(Answer.Client), ' missed=', Answer.Missed, ' more=', Answer.More, ' [');
  for var I := 0 to High(Answer.Events) do
  begin
    if I > 0 then
      Write(', ');
    Write(Answer.Events[I].Seq, ' kind ', Answer.Events[I].Kind, ' ', Answer.Events[I].Method,
      ' ', TCbor.Deserialize<string>(Answer.Events[I].Body));
  end;
  WriteLn(']');
end;

// Calls the handler 'ping' and shows what it answered.
procedure Ping(const Server: THttpServer; const Name, Headers: string);
begin
  Post(Server, Envelope(1, 'ping', TCbor.Serialize<string>(Name)), Headers);
  WriteLn(Name, ': ', LastStatus, ' ', TCbor.Deserialize<string>(LastEnvelope.Body));
end;

procedure Notify(const Peer: TRpcPeer; const Name, Value: string);
begin
  try
    Peer.Notify<string>(Name, Value);
    WriteLn('  notify ', Name, ': queued');
  except
    on E: ERemoteError do
      WriteLn('  notify ', Name, ': ERemoteError ', E.Kind, ' ', E.Message);
    on E: Exception do
      WriteLn('  notify ', Name, ': ', E.ClassName, ' ', E.Message);
  end;
end;

function NewServer(const Rpc: TRpcHttpServer): THttpServer;
begin
  Result := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := Rpc.Handle(Request);
    end
  );
end;

begin
  var Handlers := TRpcHandlers.Create;
  // Notifies the caller twice through the context's Peer, and tells what the Peer is
  Handlers.Register<string, string>('ping',
    function(Context: TRpcContext; S: string): string
    begin
      var Peer := Context.Peer;
      Result := '[' + Peer.Identity + '] ' + Named(Peer.ClientId);
      for var I := 1 to 2 do
        try
          Peer.Notify<string>('pong', S + ' ' + IntToStr(I));
        except
          on E: ERemoteError do
          begin
            Result := Result + ' ERemoteError ' + E.Message;
            Break;
          end;
        end;
    end);

  var Options := TRpcHttpServerOptions.Default;
  Options.MaxBatchEvents := 2;
  Options.Authorize :=
      function(const Request: THttpServerRequest; var Identity: string): Boolean
      begin
        Identity := Request.BearerToken;
        Result := True;
      end;
  var Rpc := TRpcHttpServer.Create(Handlers, Options);
  var Server := NewServer(Rpc);
  const Alice = 'Authorization: Bearer alice'#13#10;
  const Bob = 'Authorization: Bearer bob'#13#10;

  WriteLn('-- the first rpc.poll gives an ID');
  var A := Poll(Server, 'first', 0, Alice);
  WriteLn('the ID has ', Length(A), ' digits');
  Ping(Server, 'without the header', Alice);
  Ping(Server, 'with the header', Alice + ClientHeader(A));
  Ping(Server, 'an unknown client', Alice + ClientHeader('feed'));
  // Another identity does not see alice's client
  Ping(Server, 'another identity', Bob + ClientHeader(A));

  WriteLn('-- the events, at most MaxBatchEvents at a time');
  Ping(Server, 'again', Alice + ClientHeader(A));
  Poll(Server, 'take', 0, Alice + ClientHeader(A));
  // Until after confirms them, the same events come again
  Poll(Server, 'take again', 0, Alice + ClientHeader(A));
  Poll(Server, 'after 2', 2, Alice + ClientHeader(A));
  // An after beyond the last confirms all of them
  Poll(Server, 'after 99', 99, Alice + ClientHeader(A));
  Poll(Server, 'empty', 0, Alice + ClientHeader(A));

  WriteLn('-- an unknown ID is given anew, with missed');
  Poll(Server, 'unknown', 0, Alice + ClientHeader('0123456789abcdef0123456789abcdef'));
  var B := Poll(Server, 'alice''s ID as bob', 0, Bob + ClientHeader(A));
  Poll(Server, 'bob''s own', 0, Bob + ClientHeader(B));

  WriteLn('-- Peer and Peers');
  var Peers := Rpc.Peers('alice');
  Write('peers of alice:');
  for var P in Peers do
    Write(' ', Named(P.ClientId), ' [', P.Identity, ']');
  WriteLn;
  Notify(Peers[0], 'news', 'to the first');
  Notify(Peers[High(Peers)], 'news', 'to the last');
  Poll(Server, 'the first', 0, Alice + ClientHeader(A));
  var Again := Rpc.Peer('alice', A);
  WriteLn('Peer(alice, A): ', Named(Again.ClientId), ' [', Again.Identity, ']');
  Notify(Again, 'news', 'made again');
  Notify(Again, 'a b', 'not a name');
  Poll(Server, 'the first', 1, Alice + ClientHeader(A));
  var Gone := Rpc.Peer('bob', A);
  WriteLn('Peer(bob, A): ', Named(Gone.ClientId), ' [', Gone.Identity, ']');
  Notify(Gone, 'news', 'lost');
  Notify(Rpc.Peer('alice', ''), 'news', 'lost');
  Write('peers of nobody:', Length(Rpc.Peers('nobody')));
  WriteLn;
  Rpc.Queue.Remove('alice', A);
  Notify(Again, 'news', 'after Remove');

  WriteLn('-- refused input');
  Post(Server, Envelope(2, 'rpc.poll', PollBody(0)), Alice);
  WriteLn('as a notification: ', LastStatus, ' kind ', LastEnvelope.Kind);
  Post(Server, Envelope(1, 'rpc.poll', TCbor.Serialize<Integer>(1)), Alice);
  WriteLn('not a map: ', LastStatus, ' [', LastEnvelope.Error, '] ', LastEnvelope.Message);
  var Text := Default(TTextPoll);
  Text.After := 'one';
  Post(Server, Envelope(1, 'rpc.poll', TCbor.Serialize<TTextPoll>(Text)), Alice);
  WriteLn('a text after: ', LastStatus, ' [', LastEnvelope.Error, '] ', LastEnvelope.Message);
  var Signed := Default(TSignedPoll);
  Signed.After := -1;
  Post(Server, Envelope(1, 'rpc.poll', TCbor.Serialize<TSignedPoll>(Signed)), Alice);
  WriteLn('a negative after: ', LastStatus, ' [', LastEnvelope.Error, '] ',
    LastEnvelope.Message);
  // wait is read and not used
  var Waiting := Default(TPoll);
  Waiting.Wait := 30000;
  Post(Server, Envelope(1, 'rpc.poll', TCbor.Serialize<TPoll>(Waiting)), Alice);
  WriteLn('with wait: ', LastStatus, ' kind ', LastEnvelope.Kind);

  WriteLn('-- the bytes of an answer (Http.md 5.4)');
  var Example := TRpcHttpServerOptions.Default;
  Example.Queue := TExampleQueue.Create;
  Post(NewServer(TRpcHttpServer.Create(Handlers, Example)), Envelope(1, 'rpc.poll', PollBody(0)));
  WriteLn(LastStatus, ' kind ', LastEnvelope.Kind, ' id ', LastEnvelope.Id);
  WriteLn(Hex(LastEnvelope.Body));
end.
