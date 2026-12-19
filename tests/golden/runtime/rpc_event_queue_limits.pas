// puy-test: clock=0, random-sequence=12345
program RpcEventQueueLimits;

// The limits of the event queue in memory (docs/spec/stdlib/Puy.IO.Rpc/Http.md 6.2): the
// defaults, MaxClients (ERpcQueueFull), MaxClientsPerIdentity (drops the client of the identity
// whose last Take is the oldest; not for the identity ''), ClientTimeout on the virtual clock
// (dropped by Take, Push and Clients), and a limit less than 1.

uses
  System.SysUtils, Puy.IO.Rpc, Puy.Testing;

var
  Ids: TArray<string>;

function Name(const Id: string): string;
begin
  for var I := 0 to High(Ids) do
    if Ids[I] = Id then
      Exit(IntToStr(I + 1));
  Result := '?';
end;

function NewId(const Queue: IRpcEventQueue; const Identity: string): string;
begin
  Result := Queue.Take(Identity, '', 0, 10).ClientId;
  Ids := Ids + [Result];
end;

procedure ShowClients(const Queue: IRpcEventQueue; const Identity: string);
begin
  Write('clients of ''', Identity, ''':');
  for var Id in Queue.Clients(Identity) do
    Write(' ', Name(Id));
  Writeln;
end;

procedure TryCreate(const Options: TRpcEventQueueOptions);
begin
  try
    var Queue: IRpcEventQueue := TRpcMemoryEventQueue.Create(Options);
    Writeln('created');
  except
    on E: Exception do
      Writeln(E.ClassName, ': ', E.Message);
  end;
end;

begin
  TTestClock.Freeze;

  var Defaults := TRpcEventQueueOptions.Default;
  Writeln('defaults: MaxEvents=', Defaults.MaxEvents, ' MaxClients=', Defaults.MaxClients,
    ' MaxClientsPerIdentity=', Defaults.MaxClientsPerIdentity,
    ' ClientTimeout=', Defaults.ClientTimeout);

  // MaxClients: no new ID beyond it, under any identity
  var Options := TRpcEventQueueOptions.Default;
  Options.MaxClients := 2;
  var Queue: IRpcEventQueue := TRpcMemoryEventQueue.Create(Options);
  NewId(Queue, 'alice');
  NewId(Queue, '');
  try
    Queue.Take('bob', '', 0, 10);
    Writeln('no exception');
  except
    on E: ERpcQueueFull do
      Writeln(E.ClassName, ': ', E.Message);
  end;
  // Removing one makes room
  Queue.Remove('alice', Ids[0]);
  NewId(Queue, 'bob');
  ShowClients(Queue, 'bob');

  // MaxClientsPerIdentity: the client whose last Take is the oldest goes, not the oldest ID
  Ids := nil;
  Options := TRpcEventQueueOptions.Default;
  Options.MaxClientsPerIdentity := 3;
  Queue := TRpcMemoryEventQueue.Create(Options);
  var C1 := NewId(Queue, 'alice');
  TTestClock.Advance(10);
  var C2 := NewId(Queue, 'alice');
  TTestClock.Advance(10);
  NewId(Queue, 'alice');
  TTestClock.Advance(10);
  Queue.Take('alice', C1, 0, 10);
  NewId(Queue, 'bob');
  ShowClients(Queue, 'alice');
  NewId(Queue, 'alice');
  ShowClients(Queue, 'alice');
  ShowClients(Queue, 'bob');
  Writeln('push to the dropped client: ', Queue.Push('alice', C2, 'tick', nil));
  TTestClock.Advance(10);
  NewId(Queue, 'alice');
  ShowClients(Queue, 'alice');
  // Of the clients whose last Take is as old (1 and 5), the oldest ID goes
  NewId(Queue, 'alice');
  ShowClients(Queue, 'alice');
  // Not for the identity '' (everyone's, without Authorize)
  for var I := 1 to 5 do
    NewId(Queue, '');
  ShowClients(Queue, '');

  // ClientTimeout: a client is dropped ClientTimeout after its last Take
  Ids := nil;
  Options := TRpcEventQueueOptions.Default;
  Options.ClientTimeout := 1000;
  Queue := TRpcMemoryEventQueue.Create(Options);
  var T1 := NewId(Queue, '');
  TTestClock.Advance(400);
  var T2 := NewId(Queue, '');
  Queue.Push('', T2, 'tick', nil);
  TTestClock.Advance(599);
  ShowClients(Queue, '');
  TTestClock.Advance(1);
  ShowClients(Queue, '');
  Writeln('push to the timed out client: ', Queue.Push('', T1, 'tick', nil));
  // A Take moves the limit on; a Push does not
  TTestClock.Advance(399);
  var Batch := Queue.Take('', T2, 0, 10);
  Writeln('take of 2: ', Name(Batch.ClientId), ' events=', Length(Batch.Events));
  TTestClock.Advance(999);
  Writeln('push to 2: ', Queue.Push('', T2, 'tick', nil));
  TTestClock.Advance(1);
  Writeln('push to 2 after its time: ', Queue.Push('', T2, 'tick', nil));
  // The timed out ID given again is unknown: a new ID, missed, numbered from 1
  Batch := Queue.Take('', T2, 0, 10);
  Ids := Ids + [Batch.ClientId];
  Writeln('take of the timed out ID: ', Name(Batch.ClientId), ' missed=', Batch.Missed);
  Queue.Push('', Batch.ClientId, 'tick', nil);
  Writeln('first number: ', Queue.Take('', Batch.ClientId, 0, 10).Events[0].Seq);
  // Take alone drops a client past its time (nothing else touched the queue)
  var T4 := NewId(Queue, 'dave');
  Queue.Push('dave', T4, 'tick', nil);
  TTestClock.Advance(1000);
  Batch := Queue.Take('dave', T4, 0, 10);
  Ids := Ids + [Batch.ClientId];
  Writeln('take of 4 after its time: ', Name(Batch.ClientId), ' missed=', Batch.Missed,
    ' events=', Length(Batch.Events));

  // A limit less than 1
  Options := TRpcEventQueueOptions.Default;
  Options.MaxEvents := 0;
  TryCreate(Options);
  Options := TRpcEventQueueOptions.Default;
  Options.MaxClients := -1;
  TryCreate(Options);
  Options := TRpcEventQueueOptions.Default;
  Options.MaxClientsPerIdentity := 0;
  TryCreate(Options);
  Options := TRpcEventQueueOptions.Default;
  Options.ClientTimeout := 0;
  TryCreate(Options);
  Options := Default(TRpcEventQueueOptions);
  TryCreate(Options);
end.
