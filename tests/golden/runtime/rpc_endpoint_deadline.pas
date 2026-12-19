// puy-test: clock=0
program RpcEndpointDeadline;

// TRpcEndpoint on the virtual clock: the caller's deadline reaches the handler, a caller that
// times out or is canceled stops the handler, MaxConcurrentCalls holds back the requests over it,
// Close lets the running handlers answer first and drops a request waiting for a slot, a call
// after the peer's end and the calls waiting when Serve is canceled end with ERemoteError
// (Disconnected).
uses
  System.SysUtils, System.Classes, System.TimeSpan, Puy.Isolates, Puy.IO.Messages, Puy.IO.Rpc,
  Puy.Tasks;

type
  // One direction of the connection is a channel of messages; Close ends it.
  TMemoryConnection = class(TRefObject, IMessageConnection)
  private
    FIn: TChannel<TBytes>;
    FOut: TChannel<TBytes>;
    FName: string;
    FTap: Boolean;
  public
    constructor Create(const Name: string; const AIn, AOut: TChannel<TBytes>);
    procedure SendMessage(const Data: TBytes);
    function ReceiveMessage(out Data: TBytes): Boolean;
    procedure CloseSend;
    procedure Close;
    property Tap: Boolean read FTap write FTap;
  end;

constructor TMemoryConnection.Create(const Name: string; const AIn, AOut: TChannel<TBytes>);
begin
  inherited Create;
  FName := Name;
  FIn := AIn;
  FOut := AOut;
end;

procedure TMemoryConnection.SendMessage(const Data: TBytes);
begin
  if FTap then
  begin
    var Hex := '';
    for var B in Data do
      Hex := Hex + IntToHex(B, 2) + ' ';
    WriteLn('  ', FName, ' sends ', Trim(Hex));
  end;
  FOut.Send(Data);
end;

function TMemoryConnection.ReceiveMessage(out Data: TBytes): Boolean;
begin
  Data := nil;
  try
    Data := FIn.Receive;
    Result := True;
  except
    on E: EChannelClosed do
      Result := False;
  end;
end;

procedure TMemoryConnection.CloseSend;
begin
  FOut.Close;
end;

procedure TMemoryConnection.Close;
begin
  FOut.Close;
  WriteLn('  ', FName, ' closed');
end;

procedure Connect(out A, B: TMemoryConnection);
begin
  var AToB := TChannel<TBytes>.Create(8);
  var BToA := TChannel<TBytes>.Create(8);
  A := TMemoryConnection.Create('client', BToA, AToB);
  B := TMemoryConnection.Create('server', AToB, BToA);
end;

var
  ClientConnection, ServerConnection: TMemoryConnection;
  Client, Server: TRpcEndpoint;
  Active: Integer;

procedure Pair;
begin
  Connect(ClientConnection, ServerConnection);
  Server := TRpcEndpoint.Create(ServerConnection);
  Client := TRpcEndpoint.Create(ClientConnection);
  Server.Register<Integer, string>('sleep',
    function(Ms: Integer): string
    begin
      var Left: TTimeSpan;
      if TTask.TryGetTimeRemaining(Left) then
        WriteLn('  handler: sleep ', Ms, ', ', Left.TotalMilliseconds:0:0, ' ms left')
      else
        WriteLn('  handler: sleep ', Ms, ', no deadline');
      try
        Sleep(Ms);
      except
        on E: Exception do
        begin
          WriteLn('  handler: stopped by ', E.ClassName);
          raise;
        end;
      end;
      Result := 'slept ' + IntToStr(Ms);
    end);
  Server.Register<Integer, Integer>('busy',
    function(N: Integer): Integer
    begin
      Inc(Active);
      WriteLn('  busy ', N, ' starts, ', Active, ' running');
      Sleep(10);
      Dec(Active);
      Result := N;
    end);
end;

procedure Report(const Title: string; const E: Exception);
begin
  if E is ERemoteError then
    WriteLn(Title, ': ERemoteError ', ERemoteError(E).Kind, ' [', ERemoteError(E).RemoteClassName,
      '] ', E.Message)
  else
    WriteLn(Title, ': ', E.ClassName, ': ', E.Message);
end;

begin
  Pair;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      G.Future(procedure begin Client.Serve end);

      WriteLn('no deadline: ', Client.Call<Integer, string>('sleep', 10));
      TTask.WithTimeout(500,
        procedure
        begin
          WriteLn('within 500: ', Client.Call<Integer, string>('sleep', 10));
        end);

      // The caller's deadline passes: both sides stop
      try
        TTask.WithTimeout(100,
          procedure
          begin
            Client.Call<Integer, string>('sleep', 1000);
          end);
      except
        on E: Exception do
          Report('timed out', E);
      end;

      // The caller is canceled: the handler is canceled, and no response comes back
      var Caller := G.Future(
        procedure
        begin
          try
            Client.Call<Integer, string>('sleep', 1000);
          except
            on E: Exception do
              Report('canceled', E);
          end;
        end);
      Sleep(20);
      Caller.Cancel;
      Caller.Wait;
      Sleep(5);

      Server.Close;
    end);
  WriteLn('first pair done');

  Pair;
  Server.MaxConcurrentCalls := 2;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      G.Future(procedure begin Client.Serve end);
      // Two handlers at most; the others wait for a slot
      var Calls: TArray<ITask> := nil;
      for var I := 1 to 5 do
      begin
        var N := I;
        Calls := Calls + [G.Future(
          procedure
          begin
            WriteLn('busy ', N, ' -> ', Client.Call<Integer, Integer>('busy', N));
          end)];
      end;
      TTask.WaitForAll(Calls);

      // Close lets the handler running answer; a call after Close is refused
      var Slow := G.Future(
        procedure
        begin
          WriteLn('slow: ', Client.Call<Integer, string>('sleep', 50));
        end);
      Sleep(1);
      Client.Close;
      WriteLn('client closed');
      Slow.Wait;
    end);
  WriteLn('second pair done');

  // A request waiting for a slot when Close comes is dropped like one after Close: its handler
  // does not run, and the caller's call ends with the server's end
  Pair;
  Server.MaxConcurrentCalls := 1;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      G.Future(procedure begin Client.Serve end);
      var First := G.Future(
        procedure
        begin
          WriteLn('first: ', Client.Call<Integer, string>('sleep', 30));
        end);
      Sleep(1);
      var Second := G.Future(
        procedure
        begin
          try
            WriteLn('second: ', Client.Call<Integer, string>('sleep', 7));
          except
            on E: Exception do
              Report('second', E);
          end;
        end);
      Sleep(1);
      Server.Close;
      First.Wait;
      Second.Wait;
      Client.Close;
    end);
  WriteLn('third pair done');

  // The peer ended: a call is refused at once
  Pair;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      G.Future(procedure begin Client.Serve end);
      Server.Close;
      Sleep(1);
      try
        Client.Call<Integer, string>('sleep', 1);
      except
        on E: Exception do
          Report('after the peer ended', E);
      end;
    end);

  // Serve is canceled: the call waiting ends, the handler is canceled, Serve raises
  Pair;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      var Serving := G.Future(procedure begin Client.Serve end);
      var Waiting := G.Future(
        procedure
        begin
          try
            Client.Call<Integer, string>('sleep', 1000);
          except
            on E: Exception do
              Report('Serve canceled', E);
          end;
        end);
      Sleep(10);
      Serving.Cancel;
      try
        Serving.Wait;
      except
        on E: Exception do
          Report('Serve', E);
      end;
      Waiting.Wait;
      Server.Close;
    end);
  WriteLn('done');
end.
