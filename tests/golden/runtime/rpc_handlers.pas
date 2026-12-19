// puy-test: clock=0
program RpcHandlers;

// The handler tables apart from an endpoint (TRpcHandlers) and the context of a call: both forms
// of Register, Contains, an endpoint's own table before its SharedHandlers, a context's Method,
// Identity and Peer (the endpoint itself), a Peer kept after the handler returned, Notify through
// TRpcPeer on an endpoint and on a port of its own, the identity of the connection below written
// before Serve (replaced by rpc.authenticate; no writing once Serve started), and the misuses
// with their routines' names.
uses
  System.SysUtils, System.Classes, Puy.Isolates, Puy.IO.Messages, Puy.IO.Rpc, Puy.Tasks;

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

  // A port of its own: Notify prints what it would post
  TPrintPeer = class(TRpcPeer)
  protected
    procedure PostNotification(const Name: string; const Body: TBytes); override;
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

procedure TPrintPeer.PostNotification(const Name: string; const Body: TBytes);
begin
  WriteLn('print peer: ', Name, ', ', Length(Body), ' bytes');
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

procedure TryCall(const Client: TRpcEndpoint; const Name, Arg: string);
begin
  try
    WriteLn(Name, ': ', Client.Call<string, string>(Name, Arg));
  except
    on E: ERemoteError do
      WriteLn(Name, ': ', E.Kind, ': ', E.Message);
  end;
end;

var
  ClientConnection, ServerConnection: TMemoryConnection;
  Client, Server: TRpcEndpoint;
  Shared: TRpcHandlers;
  Kept: TRpcPeer;
  Progress: TChannel<string>;

begin
  Shared := TRpcHandlers.Create;
  // The plain form and the form that takes the context, told apart by the anonymous method
  Shared.Register<string, string>('shared.echo',
    function(S: string): string
    begin
      Result := 'shared echo ' + S;
    end);
  Shared.Register<string, string>('whoami',
    function(Context: TRpcContext; S: string): string
    begin
      Result := Format('method %s, identity [%s], peer is the server: %s',
        [Context.Method, Context.Identity, BoolToStr(Context.Peer = Server, True)]);
    end);
  Shared.Register<string, string>('owned',
    function(S: string): string
    begin
      Result := 'from the shared table';
    end);
  Shared.Register<string, Integer>('start',
    function(Context: TRpcContext; S: string): Integer
    begin
      // The peer outlives the call: progress is notified after the response
      Kept := Context.Peer;
      Context.Peer.Notify<string>('progress', S + ' started');
      Result := 1;
    end);
  WriteLn('contains: ', Shared.Contains('whoami'), ' ', Shared.Contains('missing'), ' ',
    Shared.Contains('a b'));

  Connect(ClientConnection, ServerConnection);
  Server := TRpcEndpoint.Create(ServerConnection);
  Client := TRpcEndpoint.Create(ClientConnection);
  WriteLn('shared by default: ', Server.SharedHandlers = nil);
  Server.SharedHandlers := Shared;
  // The endpoint's own table wins over the shared one
  Server.Register<string, string>('owned',
    function(S: string): string
    begin
      Result := 'from the endpoint''s table';
    end);
  Server.Register<string, string>('endpoint.context',
    function(Context: TRpcContext; S: string): string
    begin
      Result := Format('%s by [%s]', [Context.Method, Context.Identity]);
    end);
  Server.RequireAuthentication(
    function(const Credential: string; var Identity: string): Boolean
    begin
      Identity := 'user:' + Credential;
      Result := True;
    end);
  // The identity of the connection below; rpc.authenticate replaces it
  Server.Identity := 'below:alice';
  WriteLn('identity before Serve: ', Server.Identity);
  Progress := TChannel<string>.Create(4);
  Client.Register<string, Integer>('progress',
    function(S: string): Integer
    begin
      Progress.Send(S);
      Result := 0;
    end);

  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      G.Future(procedure begin Client.Serve end);
      Client.Authenticate('alice');
      WriteLn('server identity: ', Server.Identity, ', client id: [', Server.ClientId, ']');
      TryCall(Client, 'shared.echo', 'hi');
      TryCall(Client, 'whoami', '');
      TryCall(Client, 'owned', '');
      TryCall(Client, 'endpoint.context', '');
      TryCall(Client, 'missing', '');
      // A registration in the shared table after Serve started takes effect
      Shared.Register<string, string>('late',
        function(S: string): string
        begin
          Result := 'late ' + S;
        end);
      TryCall(Client, 'late', 'one');
      Misuse('SharedHandlers while serving', procedure begin Server.SharedHandlers := nil end);
      Misuse('Identity while serving', procedure begin Server.Identity := 'x' end);

      WriteLn('start: ', Client.Call<string, Integer>('start', 'job'));
      WriteLn('progress: ', Progress.Receive);
      Kept.Notify<string>('progress', 'job done');
      WriteLn('progress: ', Progress.Receive);
      Misuse('endpoint notify name', procedure begin Kept.Notify<string>('a b', 'x') end);
      Client.Close;
    end);
  Misuse('SharedHandlers after Serve', procedure begin Server.SharedHandlers := Shared end);
  Misuse('notify after Close', procedure begin Client.Notify<string>('progress', 'x') end);
  Misuse('Identity after Serve', procedure begin Server.Identity := 'x' end);

  // Without RequireAuthentication the identity written before Serve is the context's
  Connect(ClientConnection, ServerConnection);
  Server := TRpcEndpoint.Create(ServerConnection);
  Client := TRpcEndpoint.Create(ClientConnection);
  Server.SharedHandlers := Shared;
  Server.Identity := 'u-1001';
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      G.Future(procedure begin Server.Serve end);
      G.Future(procedure begin Client.Serve end);
      TryCall(Client, 'whoami', '');
      Client.Close;
    end);

  var Peer: TRpcPeer := TPrintPeer.Create;
  Peer.Notify<Integer>('count', 7);
  Peer.Notify<string>('rpc.reserved', 'names may be sent');
  WriteLn('print peer identity: [', Peer.Identity, '], client id: [', Peer.ClientId, ']');
  Misuse('peer notify name', procedure begin Peer.Notify<Integer>('', 1) end);

  var Table := TRpcHandlers.Create;
  Misuse('bad name',
    procedure begin Table.Register<string, string>('a b', TFunc<string, string>(nil)) end);
  Misuse('reserved',
    procedure
    begin
      Table.Register<string, string>('rpc.x',
        function(S: string): string
        begin
          Result := S;
        end);
    end);
  Misuse('nil handler',
    procedure begin Table.Register<string, string>('a', TFunc<string, string>(nil)) end);
  Misuse('nil context handler',
    procedure
    begin
      Table.Register<string, string>('a', TFunc<TRpcContext, string, string>(nil))
    end);
  Table.Register<string, string>('a',
    function(Context: TRpcContext; S: string): string
    begin
      Result := S;
    end);
  Misuse('twice',
    procedure
    begin
      Table.Register<Integer, Integer>('a',
        function(X: Integer): Integer
        begin
          Result := X;
        end);
    end);
  var Other := TRpcEndpoint.Create(TMemoryStream.Create);
  Misuse('endpoint context form, reserved',
    procedure
    begin
      Other.Register<string, string>('rpc.authenticate',
        function(Context: TRpcContext; S: string): string
        begin
          Result := S;
        end);
    end);
  Misuse('endpoint context form, nil',
    procedure
    begin
      Other.Register<string, string>('a', TFunc<TRpcContext, string, string>(nil))
    end);
  Other.Close;
end.
