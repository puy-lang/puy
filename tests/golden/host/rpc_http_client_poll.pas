// puy-test: test-net, clock=0, random-sequence=12345
program RpcHttpClientPoll;

// OnEvent<T> and Poll of TRpcHttpClient (docs/spec/stdlib/Puy.IO.Rpc/Http.md 7.2, 7.3) over the
// runner's loopback network, with the stopped clock moving to the timers: against
// TRpcHttpServer, Call and Notify wait for the first rpc.poll so that the handler has the
// client's ID, and the events come in the order of their numbers, with no wait while more are
// left. Against a server that answers from a script: events sent again are dropped, a new ID
// starts the numbers again and calls OnMissed, events of no handler are dropped, a body that does
// not make T and a handler that fails go to OnPollError, Retry-After (seconds or an HTTP-date)
// makes the wait longer, 401 and 403 end Poll with ERemoteError. Then the checks of Poll and
// OnEvent, Close letting go of the handlers, OnPollError raising, a failed connection (Call from
// OnPollError does not wait for the first poll), the jitter, the task of Poll canceled in a
// handler and in a poll under way (not given to OnPollError), and Close in the
// wait and in a poll under way.

uses
  System.SysUtils, System.Classes, System.Diagnostics, Puy.Net.Sockets, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Net.HttpClient, Puy.Net.HttpRpc, Puy.IO.Rpc, Puy.Cbor,
  Puy.Serialization, Puy.Tasks;

type
  [SerialOmitDefault]
  TEvent = record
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
  TAnswer = record
    [SerialName('client')]
    Client: string;
    [SerialName('events')]
    Events: TArray<TEvent>;
    [SerialName('missed')]
    Missed: Boolean;
    [SerialName('more')]
    More: Boolean;
  end;

  [SerialOmitDefault]
  TPoll = record
    [SerialName('after')]
    After: UInt64;
  end;

  // One answer of the script
  TStep = record
    Status: Integer;
    Body: TBytes;
    RetryAfter: string;
  end;

var
  Rpc: TRpcHttpServer;
  Clock: TStopwatch;
  Steps: TArray<TStep>;
  NextStep: Integer;

function KindName(Kind: TRemoteErrorKind): string;
begin
  Result := '';
  case Kind of
    TRemoteErrorKind.Exception: Result := 'Exception';
    TRemoteErrorKind.MethodNotFound: Result := 'MethodNotFound';
    TRemoteErrorKind.BadRequest: Result := 'BadRequest';
    TRemoteErrorKind.Canceled: Result := 'Canceled';
    TRemoteErrorKind.Disconnected: Result := 'Disconnected';
    TRemoteErrorKind.Unauthorized: Result := 'Unauthorized';
  end;
end;

function Describe(const E: Exception): string;
begin
  if E is ERemoteError then
    Result := 'ERemoteError [' + KindName(ERemoteError(E).Kind) + ']: ' + E.Message
  else
    Result := E.ClassName + ': ' + E.Message;
end;

function Now: string;
begin
  Result := IntToStr(Clock.ElapsedMilliseconds) + ' ms';
end;

// The method and the number the client sent, with its ID.
procedure ShowRequest(const Request: THttpServerRequest);
begin
  var Env := TCbor.Deserialize<TRpcEnvelope>(Request.ContentAsBytes);
  var Line := '  server at ' + Now + ': ' + Env.Method;
  if Env.Method = 'rpc.poll' then
    Line := Line + ' after ' + IntToStr(Int64(TCbor.Deserialize<TPoll>(Env.Body).After));
  WriteLn(Line, ' client [', Request.Headers.Value('Puy-Rpc-Client'), ']');
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/rpc' then
  begin
    // The body is Rpc's to read
    WriteLn('  server at ', Now, ': client [', Request.Headers.Value('Puy-Rpc-Client') <> '', ']');
    Exit(Rpc.Handle(Request));
  end;
  if Request.Path = '/script' then
  begin
    ShowRequest(Request);
    var Step := Steps[NextStep];
    Inc(NextStep);
    Result := THttpServerResponse.Bytes(Step.Body, 'application/cbor', Step.Status);
    if Step.RetryAfter <> '' then
      Result := Result.WithHeader('Retry-After', Step.RetryAfter);
    Exit;
  end;
  if Request.Path = '/stuck' then
  begin
    WriteLn('  server at ', Now, ': a poll that is not answered');
    Sleep(100000);
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function Event(Seq: UInt64; const Method: string; const Body: TBytes): TEvent;
begin
  Result := Default(TEvent);
  Result.Kind := 2;
  Result.Method := Method;
  Result.Body := Body;
  Result.Seq := Seq;
end;

function Tick(Seq: UInt64; Value: Integer): TEvent;
begin
  Result := Event(Seq, 'tick', TCbor.Serialize<Integer>(Value));
end;

procedure Answer(const Client: string; Missed: Boolean; const Events: TArray<TEvent>);
begin
  var Body := Default(TAnswer);
  Body.Client := Client;
  Body.Missed := Missed;
  Body.Events := Events;
  var Env := Default(TRpcEnvelope);
  Env.Kind := 3;
  Env.Body := TCbor.Serialize<TAnswer>(Body);
  var Step := Default(TStep);
  Step.Status := 200;
  Step.Body := TCbor.Serialize<TRpcEnvelope>(Env);
  Steps := Steps + [Step];
end;

procedure Fail(Status: Integer; const Body: TBytes; const RetryAfter: string = '');
begin
  var Step := Default(TStep);
  Step.Status := Status;
  Step.Body := Body;
  Step.RetryAfter := RetryAfter;
  Steps := Steps + [Step];
end;

procedure Expect(const Name: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(Name, ': no exception');
  except
    on E: Exception do
      WriteLn(Name, ': ', Describe(E));
  end;
end;

// Runs Poll in a task of its own beside Body, and shows how Poll ended.
procedure PollBeside(const Client: TRpcHttpClient; Interval, Jitter: Integer; const Body: TProc);
begin
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(
        procedure
        begin
          try
            Client.Poll(Interval, Jitter);
            WriteLn('Poll returned at ', Now);
          except
            on E: Exception do
              WriteLn('Poll raised at ', Now, ': ', Describe(E));
          end;
        end);
      if Assigned(Body) then
        Body();
    end);
end;

begin
  Clock := TStopwatch.StartNew;
  var Handlers := TRpcHandlers.Create;
  Handlers.Register<Integer, string>('emit',
    function(Context: TRpcContext; Count: Integer): string
    begin
      Result := 'client known: ' + BoolToStr(Context.Peer.ClientId <> '', True);
      for var I := 1 to Count do
        Context.Peer.Notify<Integer>('tick', I);
    end);
  Handlers.Register<string, Integer>('log',
    function(Context: TRpcContext; S: string): Integer
    begin
      WriteLn('  server: log ', S, ', client known: ', Context.Peer.ClientId <> '');
      Result := 0;
    end);
  var Options := TRpcHttpServerOptions.Default;
  Options.MaxBatchEvents := 2;
  Rpc := TRpcHttpServer.Create(Handlers, Options);
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);
  var Base := 'http://' + Server.LocalEndPoints[0].ToString;

  WriteLn('-- against TRpcHttpServer');
  var Client := TRpcHttpClient.Create(Base + '/rpc');
  // Overwritten with the ID the server gives
  Client.Headers.SetValue('Puy-Rpc-Client', 'forged');
  Client.OnEvent<Integer>('tick',
    procedure(V: Integer)
    begin
      WriteLn('tick ', V, ' at ', Now);
      if V = 5 then
        Client.Close;
    end);
  Clock := TStopwatch.StartNew;
  PollBeside(Client, 1000, 0,
    procedure
    begin
      // Sent once the first rpc.poll is answered, with the client's ID
      WriteLn(Client.Call<Integer, string>('emit', 5));
      Client.Notify<string>('log', 'after the first poll');
      WriteLn('the ID: ', Length(Client.ClientId), ' digits');
    end);

  WriteLn('-- against a script');
  Answer('c1', False, [Tick(1, 1), Tick(2, 2)]);
  // 2 again, then 4 before 3: in the order of the numbers, 2 dropped
  Answer('c1', False, [Tick(2, 2), Tick(4, 4), Tick(3, 3), Event(5, 'unknown', nil),
    Event(6, 'tick', TCbor.Serialize<string>('six')), Tick(7, 7)]);
  Answer('c2', True, [Tick(1, 10)]);
  Fail(503, TEncoding.UTF8.GetBytes('busy'), '3');
  // The stopped clock moves with the timers: at 6000 ms, 10 s after the epoch is 4000 ms away
  Fail(500, nil, 'Thu, 01 Jan 1970 00:00:10 GMT');
  Fail(500, nil, 'not a time');
  Fail(500, nil, 'Thu, 01 Jan 1970 00:00:01 GMT');
  Fail(200, TEncoding.UTF8.GetBytes('not cbor'));
  var Error := Default(TRpcEnvelope);
  Error.Kind := 4;
  Error.Error := 'BadRequest';
  Error.Message := 'the request of ''rpc.poll'' cannot be read';
  Fail(200, TCbor.Serialize<TRpcEnvelope>(Error));
  Fail(204, nil);
  Fail(401, nil);
  Fail(403, nil);
  var Scripted := TRpcHttpClient.Create(Base + '/script');
  Scripted.OnEvent<Integer>('tick',
    procedure(V: Integer)
    begin
      WriteLn('tick ', V, ' at ', Now);
      if V = 1 then
        Expect('Poll again',
          procedure
          begin
            Scripted.Poll(1000);
          end);
      if V = 7 then
        raise EInvalidOperation.Create('seven fails');
    end);
  Scripted.OnMissed :=
      procedure
      begin
        WriteLn('missed at ', Now);
      end;
  Scripted.OnPollError :=
      procedure(E: Exception)
      begin
        WriteLn('poll error at ', Now, ': ', Describe(E));
      end;
  Clock := TStopwatch.StartNew;
  PollBeside(Scripted, 1000, 0, nil);
  WriteLn('the ID: ', Scripted.ClientId);
  // A Poll that ended with 401 or 403 can start again, from the last number it handled
  Clock := TStopwatch.StartNew;
  PollBeside(Scripted, 1000, 0, nil);

  WriteLn('-- the checks');
  Expect('Interval 0',
    procedure
    begin
      Scripted.Poll(0);
    end);
  Expect('Jitter -1',
    procedure
    begin
      Scripted.Poll(1, -1);
    end);
  Expect('OnEvent a bad name',
    procedure
    begin
      Scripted.OnEvent<Integer>('a b',
        procedure(V: Integer)
        begin
        end);
    end);
  Expect('OnEvent a reserved name',
    procedure
    begin
      Scripted.OnEvent<Integer>('rpc.tick',
        procedure(V: Integer)
        begin
        end);
    end);
  Expect('OnEvent nil',
    procedure
    begin
      Scripted.OnEvent<Integer>('nothing', nil);
    end);
  Expect('OnEvent again',
    procedure
    begin
      Scripted.OnEvent<string>('tick',
        procedure(S: string)
        begin
        end);
    end);
  // Close lets go of the handlers (here they hold the client)
  Scripted.Close;
  Scripted.OnMissed :=
      procedure
      begin
        WriteLn(Scripted.ClientId);
      end;
  WriteLn('after Close: OnMissed ', Assigned(Scripted.OnMissed), ', OnPollError ',
    Assigned(Scripted.OnPollError));
  Expect('OnEvent after Close',
    procedure
    begin
      Scripted.OnEvent<Integer>('other',
        procedure(V: Integer)
        begin
        end);
    end);

  WriteLn('-- OnPollError raises');
  Steps := nil;
  NextStep := 0;
  Answer('r', False, [Tick(1, 1)]);
  Fail(401, nil);
  var Raising := TRpcHttpClient.Create(Base + '/script');
  Raising.OnEvent<Integer>('tick',
    procedure(V: Integer)
    begin
      raise EInvalidOperation.Create('tick fails');
    end);
  Raising.OnPollError :=
      procedure(E: Exception)
      begin
        raise EArgumentException.Create('stopped by OnPollError: ' + E.Message);
      end;
  Clock := TStopwatch.StartNew;
  PollBeside(Raising, 1000, 0, nil);
  // The event that failed is not handled again
  PollBeside(Raising, 1000, 0, nil);
  Raising.Close;

  WriteLn('-- a connection that fails');
  var Closed := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Gone := TRpcHttpClient.Create('http://' + Closed.LocalEndPoint.ToString + '/rpc');
  Closed.Close;
  var Failures := 0;
  Gone.OnPollError :=
      procedure(E: Exception)
      begin
        Inc(Failures);
        WriteLn('poll error ', Failures, ' at ', Now, ', ERemoteError: ', E is ERemoteError);
        // The first failure does not hold Call back
        if Failures = 1 then
          try
            Gone.Call<Integer, Integer>('any', 0);
          except
            on Failed: Exception do
              WriteLn('Call from OnPollError ended, ERemoteError: ', Failed is ERemoteError);
          end;
        if Failures = 2 then
          Gone.Close;
      end;
  Clock := TStopwatch.StartNew;
  PollBeside(Gone, 1000, 0, nil);

  WriteLn('-- the jitter');
  Steps := nil;
  NextStep := 0;
  for var I := 1 to 6 do
    Answer('j', False, nil);
  var Jittered := TRpcHttpClient.Create(Base + '/script');
  var Last: Int64 := 0;
  var InRange := True;
  var Different := False;
  var Count := 0;
  Clock := TStopwatch.StartNew;
  PollBeside(Jittered, 1000, 500,
    procedure
    begin
      while NextStep < 6 do
      begin
        var Seen := NextStep;
        while NextStep = Seen do
          Sleep(10);
        var At := Clock.ElapsedMilliseconds;
        if Seen > 0 then
        begin
          var Gap := At - Last;
          if (Gap < 1000) or (Gap > 1510) then
            InRange := False;
          if (Gap > 1010) then
            Different := True;
          Inc(Count);
        end;
        Last := At;
      end;
      Jittered.Close;
    end);
  WriteLn('waits between 1000 and 1500 ms: ', InRange, ', some longer than 1000 ms: ',
    Different, ', ', Count, ' waits');

  WriteLn('-- the task of Poll canceled');
  Steps := nil;
  NextStep := 0;
  Answer('k', False, [Tick(1, 1)]);
  Answer('k', False, [Tick(1, 1)]);
  Fail(401, nil);
  var Canceled := TRpcHttpClient.Create(Base + '/script');
  var Sleeps := True;
  Canceled.OnEvent<Integer>('tick',
    procedure(V: Integer)
    begin
      WriteLn('tick ', V, ' at ', Now);
      if Sleeps then
      begin
        Sleeps := False;
        Sleep(1000);
      end;
    end);
  Canceled.OnPollError :=
      procedure(E: Exception)
      begin
        WriteLn('poll error at ', Now, ': ', Describe(E));
      end;
  Clock := TStopwatch.StartNew;
  // Canceled in the handler: not a failure of the handler, and the event is not handled
  var Polling := TTask.Future(
    procedure
    begin
      Canceled.Poll(1000);
    end);
  Sleep(500);
  Polling.Cancel;
  Expect('canceled in a handler',
    procedure
    begin
      Polling.Wait;
    end);
  PollBeside(Canceled, 1000, 0, nil);
  // Canceled in a poll under way: not a failed poll either
  var StuckToo := TRpcHttpClient.Create(Base + '/stuck');
  StuckToo.OnPollError := Canceled.OnPollError;
  Clock := TStopwatch.StartNew;
  Polling := TTask.Future(
    procedure
    begin
      StuckToo.Poll(1000);
    end);
  Sleep(500);
  Polling.Cancel;
  Expect('canceled in a poll',
    procedure
    begin
      Polling.Wait;
    end);
  Canceled.Close;
  StuckToo.Close;

  WriteLn('-- Close');
  Steps := nil;
  NextStep := 0;
  Answer('w', False, nil);
  var Waiting := TRpcHttpClient.Create(Base + '/script');
  Clock := TStopwatch.StartNew;
  PollBeside(Waiting, 10000, 0,
    procedure
    begin
      Sleep(500);
      WriteLn('Close in the wait at ', Now);
      Waiting.Close;
    end);
  var Stuck := TRpcHttpClient.Create(Base + '/stuck');
  Clock := TStopwatch.StartNew;
  PollBeside(Stuck, 1000, 0,
    procedure
    begin
      Sleep(500);
      WriteLn('Close in a poll at ', Now);
      Stuck.Close;
    end);

  Running.Cancel;
  try
    Running.Wait;
  except
    on ECanceledError do
      WriteLn('server stopped');
  end;
end.
