{ TRpcEventQueueOptions }

// Default(TRpcEventQueueOptions), where the name Default means the class function.
function ZeroRpcEventQueueOptions: TRpcEventQueueOptions;
begin
  Result := Default(TRpcEventQueueOptions);
end;

class function TRpcEventQueueOptions.Default: TRpcEventQueueOptions;
begin
  Result := ZeroRpcEventQueueOptions;
  Result.MaxEvents := 1000;
  Result.MaxClients := 10000;
  Result.MaxClientsPerIdentity := 100;
  Result.ClientTimeout := 600000;
end;

{ TRpcMemoryEventQueue.TClient }

constructor TRpcMemoryEventQueue.TClient.Create(const AIdentity, AId: string; Now: Int64);
begin
  inherited Create;
  Identity := AIdentity;
  Id := AId;
  Events := TQueue<TRpcEvent>.Create;
  NextSeq := 1;
  LastTake := Now;
end;

destructor TRpcMemoryEventQueue.TClient.Destroy;
begin
  Events.Free;
  inherited;
end;

{ TRpcMemoryEventQueue }

// The ID of a client: 16 bytes of the cryptographic source as 32 lowercase hex digits (Http.md
// 5.3).
function NewRpcClientId: string;
const
  Digits = '0123456789abcdef';
begin
  var Bytes := TCryptoRandom.Bytes(16);
  Result := '';
  for var B in Bytes do
    Result := Result + Digits[B shr 4 + 1] + Digits[B and $F + 1];
end;

procedure CheckRpcQueueLimit(const Name: string; Value: Integer);
begin
  if Value < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcMemoryEventQueue.Create: %s %d is less than 1',
      [Name, Value]
    );
end;

constructor TRpcMemoryEventQueue.Create;
begin
  inherited Create;
  Init(TRpcEventQueueOptions.Default);
end;

constructor TRpcMemoryEventQueue.Create(const Options: TRpcEventQueueOptions);
begin
  inherited Create;
  Init(Options);
end;

procedure TRpcMemoryEventQueue.Init(const Options: TRpcEventQueueOptions);
begin
  CheckRpcQueueLimit('MaxEvents', Options.MaxEvents);
  CheckRpcQueueLimit('MaxClients', Options.MaxClients);
  CheckRpcQueueLimit('MaxClientsPerIdentity', Options.MaxClientsPerIdentity);
  CheckRpcQueueLimit('ClientTimeout', Options.ClientTimeout);
  FOptions := Options;
  FClients := TDictionary<string, TClient>.Create;
  FByIdentity := TDictionary<string, TList<TClient>>.Create;
  FNextSweep := High(Int64);
end;

destructor TRpcMemoryEventQueue.Destroy;
begin
  if FByIdentity <> nil then
  begin
    for var List in FByIdentity.Values do
      List.Free;
    FByIdentity.Free;
  end;
  FClients.Free;
  inherited;
end;

// The monotonic clock in milliseconds (read by the operations, not by Create)
function TRpcMemoryEventQueue.Now: Int64;
begin
  Result := TStopwatch.GetTimeStamp div (TStopwatch.Frequency div 1000);
end;

// Drops the clients whose time ran out by At (their last Take ClientTimeout or more before).
procedure TRpcMemoryEventQueue.Sweep(At: Int64);
begin
  if At < FNextSweep then
    Exit;
  FNextSweep := High(Int64);
  for var Client in FClients.Values.ToArray do
  begin
    var Ends := Client.LastTake + FOptions.ClientTimeout;
    if Ends <= At then
      Drop(Client)
    else if Ends < FNextSweep then
      FNextSweep := Ends;
  end;
end;

// The client ClientId under Identity, or nil (unknown, or under another identity).
function TRpcMemoryEventQueue.Find(const Identity, ClientId: string): TClient;
begin
  if not FClients.TryGetValue(ClientId, Result) or (Result.Identity <> Identity) then
    Result := nil;
end;

procedure TRpcMemoryEventQueue.Drop(Client: TClient);
begin
  FClients.Remove(Client.Id);
  var List: TList<TClient>;
  if FByIdentity.TryGetValue(Client.Identity, List) then
  begin
    List.Remove(Client);
    if List.Count = 0 then
    begin
      FByIdentity.Remove(Client.Identity);
      List.Free;
    end;
  end;
end;

// Gives a new ID under Identity: first drops the client of Identity whose last Take is the oldest
// when Identity (other than '') has MaxClientsPerIdentity of them, then refuses when the queue
// has MaxClients.
function TRpcMemoryEventQueue.NewClient(const Identity: string; At: Int64): TClient;
begin
  var List: TList<TClient>;
  if (Identity <> '') and FByIdentity.TryGetValue(Identity, List) and
      (List.Count >= FOptions.MaxClientsPerIdentity) then
  begin
    // The oldest ID first: of the ones whose last Take is as old, the oldest ID goes
    var Oldest := List[0];
    for var Client in List do
      if Client.LastTake < Oldest.LastTake then
        Oldest := Client;
    Drop(Oldest);
  end;
  if FClients.Count >= FOptions.MaxClients then
    raise ERpcQueueFull.Create('the event queue has no room for a new client');
  // The IDs are random: only a broken source draws one already given, which Add refuses
  var Id := NewRpcClientId;
  Result := TClient.Create(Identity, Id, At);
  FClients.Add(Id, Result);
  if not FByIdentity.TryGetValue(Identity, List) then
  begin
    List := TList<TClient>.Create;
    FByIdentity.Add(Identity, List);
  end;
  List.Add(Result);
  // Every other client runs out no later than this one
  if At + FOptions.ClientTimeout < FNextSweep then
    FNextSweep := At + FOptions.ClientTimeout;
end;

function TRpcMemoryEventQueue.Take(
  const Identity, ClientId: string;
  After: UInt64;
  MaxCount: Integer
): TRpcEventBatch;
begin
  var At := Now;
  Sweep(At);
  Result := Default(TRpcEventBatch);
  var Client := Find(Identity, ClientId);
  if Client = nil then
  begin
    Client := NewClient(Identity, At);
    Result.ClientId := Client.Id;
    // Events queued under the old ID may be lost
    Result.Missed := ClientId <> '';
    Exit;
  end;
  // Its time limit starts again; the bound of the sweeps stays a bound, as the limit only moves
  // later
  Client.LastTake := At;
  while (Client.Events.Count > 0) and (Client.Events.Peek.Seq <= After) do
    Client.Events.Dequeue;
  var Count := Client.Events.Count;
  if Count > MaxCount then
    Count := MaxCount;
  if Count < 0 then
    Count := 0;
  SetLength(Result.Events, Count);
  var I := 0;
  for var Event in Client.Events do
  begin
    if I >= Count then
      Break;
    Result.Events[I] := Event;
    Inc(I);
  end;
  Result.ClientId := Client.Id;
  Result.Missed := Client.Missed;
  Client.Missed := False;
end;

function TRpcMemoryEventQueue.Push(
  const Identity, ClientId, Method: string;
  const Body: TBytes
): Boolean;
begin
  Sweep(Now);
  var Client := Find(Identity, ClientId);
  if Client = nil then
    Exit(False);
  var Event := Default(TRpcEvent);
  Event.Seq := Client.NextSeq;
  Event.Method := Method;
  Event.Body := Body;
  Client.NextSeq := Client.NextSeq + 1;
  Client.Events.Enqueue(Event);
  if Client.Events.Count > FOptions.MaxEvents then
  begin
    Client.Events.Dequeue;
    Client.Missed := True;
  end;
  Result := True;
end;

function TRpcMemoryEventQueue.Clients(const Identity: string): TArray<string>;
begin
  Sweep(Now);
  Result := nil;
  var List: TList<TClient>;
  if not FByIdentity.TryGetValue(Identity, List) then
    Exit;
  SetLength(Result, List.Count);
  for var I := 0 to List.Count - 1 do
    Result[I] := List[I].Id;
end;

procedure TRpcMemoryEventQueue.Remove(const Identity, ClientId: string);
begin
  var Client := Find(Identity, ClientId);
  if Client <> nil then
    Drop(Client);
end;
