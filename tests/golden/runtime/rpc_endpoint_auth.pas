// puy-test: clock=0
program RpcEndpointAuth;

// RPC authentication on a message connection with a virtual clock. Check dispatch before
// authentication, identity on success, opaque failures, and the end of both Serve tasks.
uses
  Puy.Cbor,
  Puy.IO.Messages,
  Puy.IO.Rpc,
  Puy.Isolates,
  Puy.Tasks,
  System.Classes,
  System.Diagnostics,
  System.SysUtils;

type
  TMemoryConnection = class(TRefObject, IMessageConnection)
  private
    FInput: TChannel<TBytes>;
    FOutput: TChannel<TBytes>;
  public
    constructor Create(const Input, Output: TChannel<TBytes>);
    procedure SendMessage(const Data: TBytes);
    function ReceiveMessage(out Data: TBytes): Boolean;
    procedure CloseSend;
    procedure Close;
  end;

constructor TMemoryConnection.Create(const Input, Output: TChannel<TBytes>);
begin
  inherited Create;
  FInput := Input;
  FOutput := Output;
end;

procedure TMemoryConnection.SendMessage(const Data: TBytes);
begin
  FOutput.Send(Data);
end;

function TMemoryConnection.ReceiveMessage(out Data: TBytes): Boolean;
begin
  Data := nil;
  try
    Data := FInput.Receive;
    Result := True;
  except
    on E: EChannelClosed do Result := False;
  end;
end;

procedure TMemoryConnection.CloseSend;
begin
  FOutput.Close;
end;

procedure TMemoryConnection.Close;
begin
  CloseSend;
end;

procedure Pair(out Client, Server: TRpcEndpoint);
begin
  var ToClient := TChannel<TBytes>.Create(8);
  var ToServer := TChannel<TBytes>.Create(8);
  Client := TRpcEndpoint.Create(TMemoryConnection.Create(ToClient, ToServer));
  Server := TRpcEndpoint.Create(TMemoryConnection.Create(ToServer, ToClient));
end;

procedure StartPair(G: TTaskGroup; const Client, Server: TRpcEndpoint);
begin
  G.Future(
    procedure
    begin
      Server.Serve
    end
  );
  G.Future(
    procedure
    begin
      Client.Serve
    end
  );
end;

procedure Report(const E: ERemoteError);
begin
  WriteLn(E.Kind, ': ', E.Message, ' [', E.RemoteClassName, '] [', E.RemoteStackTrace, ']');
end;

function AcceptCredential(const Credential: string; var Identity: string): Boolean;
begin
  Sleep(5);
  Identity := 'peer:' + Credential;
  Result := True;
end;

function DoubleValue(Value: Integer): Integer;
begin
  Result := 2 * Value;
end;

procedure SuccessfulAuthentication;
var
  Client, Server: TRpcEndpoint;
  Handled: Integer;
begin
  Pair(Client, Server);
  WriteLn('initial identity: [', Server.Identity, ']');
  WriteLn('default timeout: ', Server.AuthenticationTimeout);
  Handled := 0;
  Server.Register<Integer, Integer>(
    'resize',
    function(Value: Integer): Integer
    begin
      Inc(Handled);
      Result := DoubleValue(Value);
    end
  );
  Client.Register<Integer, Integer>('double', DoubleValue);
  Server.RequireAuthentication(AcceptCredential);
  var Clock := TStopwatch.StartNew;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      StartPair(G, Client, Server);
      Client.Notify<Integer>('resize', 20);
      Client.Notify<string>('rpc.authenticate', 'ignored');
      try
        Client.Call<Integer, Integer>('resize', 7);
      except
        on E: ERemoteError do Report(E);
      end;
      WriteLn('handled before authentication: ', Handled);
      WriteLn('reverse call before authentication: ', Server.Call<Integer, Integer>('double', 6));
      Client.Authenticate('alice');
      WriteLn('authenticated identity: [', Server.Identity, ']');
      WriteLn('call after authentication: ', Client.Call<Integer, Integer>('resize', 7));
      try
        Client.Authenticate('someone else');
      except
        on E: ERemoteError do Report(E);
      end;
      WriteLn('call after retry: ', Client.Call<Integer, Integer>('resize', 8));
      Client.Close;
    end
  );
  WriteLn('authenticated pair finished at ', Clock.ElapsedMilliseconds, ' ms');
  WriteLn('handled in total: ', Handled);
end;

procedure RejectedAuthentication(const Mode: string);
var
  Client, Server: TRpcEndpoint;
begin
  Pair(Client, Server);
  Server.RequireAuthentication(
    function(const Credential: string; var Identity: string): Boolean
    begin
      WriteLn('checking ', Mode);
      Identity := 'unverified';
      if Mode = 'exception' then
        raise Exception.Create('private verification error');
      if Mode = 'raised cancellation' then
        raise ECanceledError.Create('private verification error');
      Result := False;
    end
  );
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      StartPair(G, Client, Server);
      try
        if Mode = 'non-text' then
          Client.Call<Integer, string>('rpc.authenticate', 17)
        else if Mode = 'null' then
          Client.Call<Nullable<string>, string>('rpc.authenticate', Default(Nullable<string>))
        else
          Client.Authenticate('invalid');
      except
        on E: ERemoteError do Report(E);
      end;
    end
  );
  WriteLn(Mode, ' pair finished, identity: [', Server.Identity, ']');
end;

procedure OverlappingAuthentication;
var
  Client, Server: TRpcEndpoint;
  Attempts: Integer;
begin
  Pair(Client, Server);
  Attempts := 0;
  Server.RequireAuthentication(
    function(const Credential: string; var Identity: string): Boolean
    begin
      Inc(Attempts);
      Sleep(5);
      // An empty identity is still a successful authentication.
      Identity := '';
      Result := True;
    end
  );
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      StartPair(G, Client, Server);
      var First := G.Future(
        procedure
        begin
          WriteLn('first reply: [', Client.Call<string, string>('rpc.authenticate', 'first'), ']');
        end
      );
      Sleep(1);
      try
        Client.Authenticate('second');
      except
        on E: ERemoteError do Report(E);
      end;
      First.Wait;
      WriteLn('verification attempts: ', Attempts);
      Client.Close;
    end
  );
end;

procedure AuthenticationDeadline(Attempt: Boolean);
var
  Client, Server: TRpcEndpoint;
begin
  Pair(Client, Server);
  Server.AuthenticationTimeout := 10;
  Server.RequireAuthentication(
    function(const Credential: string; var Identity: string): Boolean
    begin
      try
        Sleep(100);
      except
        on E: ECanceledError do WriteLn('verification canceled');
      end;
      Identity := 'late';
      Result := True;
    end
  );
  var Clock := TStopwatch.StartNew;
  TTask.WithTimeout(
    200,
    procedure
    begin
      TTask.Group(
        procedure(G: TTaskGroup)
        begin
          StartPair(G, Client, Server);
          Sleep(1);
          Server.AuthenticationTimeout := 500;
          if Attempt then
            try
              Client.Authenticate('too slow');
            except
              on E: ERemoteError do Report(E);
            end;
        end
      );
    end
  );
  WriteLn('expired at ', Clock.ElapsedMilliseconds, ' ms, identity: [', Server.Identity, ']');
end;

function SlowAuthenticator(const Credential: string; var Identity: string): Boolean;
begin
  Sleep(20);
  Identity := Credential;
  Result := True;
end;

procedure RequestCanceled;
var
  Client, Server: TRpcEndpoint;
begin
  Pair(Client, Server);
  Server.RequireAuthentication(SlowAuthenticator);
  var Clock := TStopwatch.StartNew;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      StartPair(G, Client, Server);
      var Caller := G.Future(
        procedure
        begin
          try
            Client.Authenticate('canceled');
          except
            on E: ECanceledError do WriteLn('caller canceled');
          end;
        end
      );
      Sleep(1);
      Caller.Cancel;
    end
  );
  WriteLn(
    'canceled pair finished at ',
    Clock.ElapsedMilliseconds,
    ' ms, identity: [',
    Server.Identity,
    ']'
  );
end;

procedure SendAuthentication(const Wire: IMessageConnection; Timeout: Int64);
begin
  var Request := Default(TRpcEnvelope);
  Request.Kind := 1;
  Request.Id := 1;
  Request.Method := 'rpc.authenticate';
  Request.Timeout := Timeout;
  Request.Body := TCbor.Serialize<string>('too slow');
  Wire.SendMessage(TCbor.Serialize<TRpcEnvelope>(Request));
end;

procedure RequestDeadline;
var
  Client, Server: TRpcEndpoint;
begin
  Pair(Client, Server);
  Server.RequireAuthentication(SlowAuthenticator);
  // Send the wire deadline without a local call deadline, so an erroneous reply is observable.
  var Wire := Client.Connection;
  var Clock := TStopwatch.StartNew;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(
        procedure
        begin
          Server.Serve
        end
      );
      SendAuthentication(Wire, 5);
      var Data: TBytes;
      if Wire.ReceiveMessage(Data) then
        WriteLn('request deadline reply: ', TCbor.Deserialize<TRpcEnvelope>(Data).Error)
      else
        WriteLn('request deadline: end of messages');
      Wire.CloseSend;
    end
  );
  WriteLn(
    'request expired at ',
    Clock.ElapsedMilliseconds,
    ' ms, identity: [',
    Server.Identity,
    ']'
  );
end;

procedure ServerInterrupted(const Mode: string);
var
  Client, Server: TRpcEndpoint;
begin
  Pair(Client, Server);
  Server.SendStackTraces := False;
  var Started := TChannel<Boolean>.Create(1);
  Server.RequireAuthentication(
    function(const Credential: string; var Identity: string): Boolean
    begin
      Started.Send(True);
      Result := SlowAuthenticator(Credential, Identity);
    end
  );
  var Wire := Client.Connection;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      var Serving := G.Future(
        procedure
        begin
          if Mode = 'Serve deadline' then
            try
              TTask.WithTimeout(
                5,
                procedure
                begin
                  Server.Serve
                end
              );
            except
              on E: ETimeoutError do WriteLn('Serve reached its own deadline');
            end
          else
            Server.Serve;
        end
      );
      SendAuthentication(Wire, 50);
      Started.Receive;
      if Mode = 'Serve canceled' then
        Serving.Cancel
      else if Mode = 'invalid envelope' then
        Wire.SendMessage(TCbor.Serialize<Integer>(0));

      var Data: TBytes;
      if Wire.ReceiveMessage(Data) then
      begin
        var Reply := TCbor.Deserialize<TRpcEnvelope>(Data);
        WriteLn(Mode, ': ', Reply.Error, ' [', Reply.RemoteClass, ']');
        WriteLn('end after error: ', not Wire.ReceiveMessage(Data));
      end
      else
        WriteLn(Mode, ': end without an error');
      Wire.CloseSend;
    end
  );
end;

procedure InvalidConfiguration;
var
  Client, Server: TRpcEndpoint;
begin
  Pair(Client, Server);
  try
    Server.Register<Integer, Integer>('rpc.x', DoubleValue);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Server.Register<Integer, Integer>('rpc. x', DoubleValue);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Server.RequireAuthentication(nil);
  except
    on E: EArgumentNilException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Client.RequireAuthentication(AcceptCredential);
  try
    Client.RequireAuthentication(AcceptCredential);
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Server.AuthenticationTimeout := 0;
  except
    on E: EArgumentOutOfRangeException do WriteLn(E.ClassName, ': ', E.Message);
  end;
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      StartPair(G, Client, Server);
      try
        Client.Authenticate('unused');
      except
        on E: ERemoteError do Report(E);
      end;
      try
        Server.RequireAuthentication(AcceptCredential);
      except
        on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
      end;
      Client.Close;
    end
  );
end;

begin
  SuccessfulAuthentication;
  RejectedAuthentication('false');
  RejectedAuthentication('exception');
  RejectedAuthentication('raised cancellation');
  RejectedAuthentication('non-text');
  RejectedAuthentication('null');
  OverlappingAuthentication;
  AuthenticationDeadline(False);
  AuthenticationDeadline(True);
  RequestCanceled;
  RequestDeadline;
  ServerInterrupted('Serve canceled');
  ServerInterrupted('Serve deadline');
  ServerInterrupted('invalid envelope');
  InvalidConfiguration;
end.
