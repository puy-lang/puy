program RpcEndpoint;

// TRpcEndpoint over a connection of two in-memory channels: Call returns the handler's result,
// both sides register and call, the peer's exception arrives as ERemoteError with its class,
// message and stack trace (or none with SendStackTraces off), an unknown name and a request that
// does not make the handler's TReq are told apart, a response that does not make TRes raises
// ESerializationError, Notify gets no response, the bytes of an envelope, and the misuses.
uses
  System.SysUtils, System.Classes, Puy.Isolates, Puy.IO.Messages, Puy.IO.Rpc, Puy.Tasks,
  Puy.Serialization;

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

  TSize = record
    Width: Integer;
    Height: Integer;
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

function Size(Width, Height: Integer): TSize;
begin
  Result := Default(TSize);
  Result.Width := Width;
  Result.Height := Height;
end;

function FirstLine(const S: string): string;
begin
  var At := Pos(#10, S);
  if At = 0 then
    Result := S
  else
    Result := Copy(S, 1, At - 1);
end;

procedure ShowRemote(const E: ERemoteError);
begin
  WriteLn(E.Kind, ' [', E.RemoteClassName, '] ', E.Message);
  if E.RemoteStackTrace = '' then
    WriteLn('  no stack trace')
  else
    WriteLn('  trace from ', FirstLine(E.RemoteStackTrace));
end;

procedure Misuse(const Title: string; const Proc: TProc);
begin
  try
    Proc();
    WriteLn(Title, ': no error');
  except
    on E: Exception do
      WriteLn(Title, ': ', E.ClassName, ': ', E.Message);
  end;
end;

var
  ClientConnection, ServerConnection: TMemoryConnection;
  Client, Server: TRpcEndpoint;

begin
  Connect(ClientConnection, ServerConnection);
  Server := TRpcEndpoint.Create(ServerConnection);
  Client := TRpcEndpoint.Create(ClientConnection);
  Server.Register<TSize, Int64>('shape.area',
    function(S: TSize): Int64
    begin
      Result := Int64(S.Width) * S.Height;
    end);
  Server.Register<string, string>('fail',
    function(S: string): string
    begin
      raise EConvertError.Create('cannot convert ' + S);
    end);
  Server.Register<string, string>('echo-back',
    function(S: string): string
    begin
      // A handler may call the other side, which serves too
      Result := Server.Call<string, string>('upper', S) + '!';
    end);
  Server.Register<string, Integer>('log',
    function(S: string): Integer
    begin
      WriteLn('  server log: ', S);
      Result := 0;
    end);
  Client.Register<string, string>('upper',
    function(S: string): string
    begin
      Result := UpperCase(S);
    end);

  Misuse('call before Serve', procedure begin Client.Call<string, string>('upper', 'x') end);

  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve; WriteLn('server: Serve returned') end);
      G.Future(procedure begin Client.Serve; WriteLn('client: Serve returned') end);

      WriteLn('area: ', Client.Call<TSize, Int64>('shape.area', Size(3, 4)));
      WriteLn('echo-back: ', Client.Call<string, string>('echo-back', 'hi'));

      try
        Client.Call<string, string>('fail', 'x');
      except
        on E: ERemoteError do
          ShowRemote(E);
      end;
      Server.SendStackTraces := False;
      try
        Client.Call<string, string>('fail', 'y');
      except
        on E: ERemoteError do
          ShowRemote(E);
      end;
      try
        Client.Call<string, string>('missing', 'x');
      except
        on E: ERemoteError do
          ShowRemote(E);
      end;
      try
        Client.Call<Integer, Int64>('shape.area', 5);
      except
        on E: ERemoteError do
          ShowRemote(E);
      end;
      // The response is read as the caller's TRes
      try
        Client.Call<TSize, string>('shape.area', Size(1, 2));
      except
        on E: ESerializationError do
          WriteLn('response: ', E.ClassName, ': ', E.Message);
      end;

      // Notify waits for nothing; an unknown name is dropped by the peer
      Client.Notify<string>('log', 'one');
      Client.Notify<string>('missing', 'two');
      Client.Notify<string>('log', 'three');
      WriteLn('area again: ', Client.Call<TSize, Int64>('shape.area', Size(5, 6)));

      // The envelopes of a request and its response
      ClientConnection.Tap := True;
      ServerConnection.Tap := True;
      Client.Call<TSize, Int64>('shape.area', Size(1, 2));
      ClientConnection.Tap := False;
      ServerConnection.Tap := False;

      Misuse('Serve again', procedure begin Client.Serve end);
      Client.Close;
      Misuse('call after Close', procedure begin Client.Call<string, string>('upper', 'x') end);
      Misuse('notify after Close', procedure begin Client.Notify<string>('log', 'x') end);
    end);
  Misuse('Serve after it returned', procedure begin Server.Serve end);

  Misuse('nil connection', procedure begin TRpcEndpoint.Create(IMessageConnection(nil)) end);
  Misuse('nil stream', procedure begin TRpcEndpoint.Create(TStream(nil)) end);
  var Other := TRpcEndpoint.Create(TMemoryStream.Create);
  // A bare nil matches both forms of Register (E0734): the handler's type picks one
  Misuse('bad name',
    procedure begin Other.Register<string, string>('a b', TFunc<string, string>(nil)) end);
  Misuse('nil handler',
    procedure begin Other.Register<string, string>('a', TFunc<string, string>(nil)) end);
  Misuse('empty name', procedure begin Other.Call<string, string>('', 'x') end);
  Misuse('long name',
    procedure begin Other.Notify<string>(StringOfChar('n', 129), 'x') end);
  Other.Register<string, string>(StringOfChar('n', 128),
    function(S: string): string
    begin
      Result := S;
    end);
  Misuse('twice',
    procedure
    begin
      Other.Register<Integer, Integer>(StringOfChar('n', 128),
        function(X: Integer): Integer
        begin
          Result := X;
        end);
    end);
  Misuse('limit 0', procedure begin Other.MaxConcurrentCalls := 0 end);
  WriteLn('defaults: ', Other.MaxConcurrentCalls, ' ', Other.SendStackTraces);
  Other.Close;
  Misuse('call after Close without Serve',
    procedure begin Other.Call<string, string>('a', 'x') end);
end.
