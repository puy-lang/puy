// puy-test: clock=0, random-sequence=12345
program RpcEventQueue;

// The event queue in memory (docs/spec/stdlib/Puy.IO.Rpc/Http.md 6.1): Take gives a new ID to
// a client without one or with an unknown one, forgets the events up to After and gives at most
// MaxCount of the rest; Push queues for known clients only and drops the oldest on overflow,
// which the next Take reports as Missed; Clients lists the IDs in the order they were given;
// Remove forgets a client. The source of random numbers does not repeat, so the IDs differ.

uses
  System.SysUtils, Puy.IO.Rpc;

procedure Show(const Name: string; const Batch: TRpcEventBatch; const Ids: array of string);
begin
  var Label_: string := '?';
  for var I := 0 to High(Ids) do
    if Ids[I] = Batch.ClientId then
      Label_ := 'client ' + IntToStr(I + 1);
  Write(Name, ': ', Label_, ' missed=', BoolToStr(Batch.Missed, True), ' [');
  for var I := 0 to High(Batch.Events) do
  begin
    if I > 0 then
      Write(', ');
    Write(Batch.Events[I].Seq, ' ', Batch.Events[I].Method, ' ',
      TEncoding.UTF8.GetString(Batch.Events[I].Body));
  end;
  Writeln(']');
end;

function Body(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

procedure ShowClients(const Queue: IRpcEventQueue; const Identity: string; const Ids: array of string);
begin
  Write('clients of ''', Identity, ''':');
  for var Id in Queue.Clients(Identity) do
  begin
    var Found: string := '?';
    for var I := 0 to High(Ids) do
      if Ids[I] = Id then
        Found := IntToStr(I + 1);
    Write(' ', Found);
  end;
  Writeln;
end;

begin
  var Queue: IRpcEventQueue := TRpcMemoryEventQueue.Create;

  // A new ID: 32 lowercase hex digits, not missed without an ID before
  var First := Queue.Take('alice', '', 0, 10);
  Writeln('id: ', First.ClientId, ' (', Length(First.ClientId), ' digits)');
  var A := First.ClientId;
  Show('first take', First, [A]);

  // Events are numbered from 1 and kept until a Take confirms them
  Writeln('push a: ', Queue.Push('alice', A, 'tick', Body('one')));
  Writeln('push b: ', Queue.Push('alice', A, 'tick', Body('two')));
  Writeln('push c: ', Queue.Push('alice', A, 'done', Body('three')));
  Show('take after 0, at most 2', Queue.Take('alice', A, 0, 2), [A]);
  Show('take after 0 again', Queue.Take('alice', A, 0, 10), [A]);
  Show('take after 2', Queue.Take('alice', A, 2, 10), [A]);
  Show('take after 3', Queue.Take('alice', A, 3, 10), [A]);
  // After beyond the last number confirms everything
  Writeln('push d: ', Queue.Push('alice', A, 'tick', Body('four')));
  Show('take after 99', Queue.Take('alice', A, 99, 10), [A]);
  Writeln('push e: ', Queue.Push('alice', A, 'tick', Body('five')));
  Show('take after 4', Queue.Take('alice', A, 4, 10), [A]);
  Show('take with MaxCount 0', Queue.Take('alice', A, 0, 0), [A]);

  // Unknown clients, and a known ID under another identity, take nothing
  Writeln('push to an unknown ID: ', Queue.Push('alice', 'nobody', 'tick', Body('x')));
  Writeln('push under another identity: ', Queue.Push('bob', A, 'tick', Body('x')));

  // A second client of alice and one of bob: the IDs differ
  var B := Queue.Take('alice', '', 0, 10).ClientId;
  var C := Queue.Take('bob', '', 0, 10).ClientId;
  Writeln('ids differ: ', (A <> B) and (B <> C) and (A <> C));
  ShowClients(Queue, 'alice', [A, B, C]);
  ShowClients(Queue, 'bob', [A, B, C]);
  ShowClients(Queue, 'carol', [A, B, C]);

  // An ID sent under another identity is unknown there: a new ID, missed, and alice's A stays
  var D := Queue.Take('bob', A, 0, 10);
  Show('take of A under bob', D, [A, B, C, D.ClientId]);
  ShowClients(Queue, 'alice', [A, B, C, D.ClientId]);
  ShowClients(Queue, 'bob', [A, B, C, D.ClientId]);

  // Remove forgets the client; its ID given again is unknown, and the new ID numbers from 1
  Queue.Remove('alice', 'nobody');
  Queue.Remove('bob', A);
  ShowClients(Queue, 'alice', [A, B, C, D.ClientId]);
  Queue.Remove('alice', A);
  ShowClients(Queue, 'alice', [A, B, C, D.ClientId]);
  Writeln('push to a removed client: ', Queue.Push('alice', A, 'tick', Body('x')));
  var Again := Queue.Take('alice', A, 5, 10);
  Writeln('new id differs: ', Again.ClientId <> A);
  Show('take of the removed ID', Again, [A, B, C, D.ClientId, Again.ClientId]);
  Writeln('push: ', Queue.Push('alice', Again.ClientId, 'tick', Body('first again')));
  Show('take after 0', Queue.Take('alice', Again.ClientId, 0, 10), [Again.ClientId]);

  // An overflow drops the oldest; the next Take reports it once
  var Options := TRpcEventQueueOptions.Default;
  Options.MaxEvents := 2;
  var Small: IRpcEventQueue := TRpcMemoryEventQueue.Create(Options);
  var S := Small.Take('', '', 0, 10).ClientId;
  for var I := 1 to 4 do
    Small.Push('', S, 'n', Body(IntToStr(I)));
  Show('take after an overflow', Small.Take('', S, 0, 10), [S]);
  Show('take again', Small.Take('', S, 0, 10), [S]);
  Show('take after 4', Small.Take('', S, 4, 10), [S]);
  Small.Push('', S, 'n', Body('5'));
  Small.Push('', S, 'n', Body('6'));
  Show('take after 4 again', Small.Take('', S, 4, 10), [S]);
end.
