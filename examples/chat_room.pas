program ChatRoom;

// A chat server and its clients over WebSocket, on the loopback interface.
// The server is an HTTP server whose handler upgrades GET /chat with TWebSocket.Accept. Each side
// puts a typed channel, TRemoteChannel<TChatLine>, on the WebSocket: a TChatLine record travels as
// one binary message (CBOR), so neither side parses text. The first line a client sends is its
// name; every later line goes to everyone in the room. A client leaves by closing its channel,
// which ends the server's for-in loop over it.
//
// For a room that only signed-in users may join, see auth_chat.pas.

uses
  Puy.IO.Channels,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.Generics.Collections,
  System.SysUtils;

type
  // What goes over the channel, both ways. From is empty in a line a client sends: the server
  // fills it in, so that no client can speak for another.
  TChatLine = record
    From: string;
    Text: string;
  end;

  TChatServer = class(TRefObject)
  private
    // The channels of the members. The handlers run in tasks of the same isolate, which take
    // turns, so the list needs no lock.
    FRoom: TList<TRemoteChannel<TChatLine>>;
    procedure Broadcast(const From, Text: string);
    procedure Chat(Ws: TWebSocket);
  public
    constructor Create;
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

function Line(const From, Text: string): TChatLine;
begin
  Result := Default(TChatLine);
  Result.From := From;
  Result.Text := Text;
end;

constructor TChatServer.Create;
begin
  inherited Create;
  FRoom := TList<TRemoteChannel<TChatLine>>.Create;
end;

destructor TChatServer.Destroy;
begin
  FRoom.Free;
  inherited;
end;

procedure TChatServer.Broadcast(const From, Text: string);
begin
  for var Member in FRoom.ToArray do
    try
      Member.Send(Line(From, Text));
    except
      // A member whose connection broke stays in the list until its own handler ends; skip it
      // instead of failing the handler that broadcasts. ESocketError covers both the WebSocket's
      // own errors (EWebSocketError) and those of the connection under it.
      on E: ESocketError do
      begin
      end;
    end;
end;

procedure TChatServer.Chat(Ws: TWebSocket);
begin
  var Channel := TRemoteChannel<TChatLine>.Create(Ws);
  var Name := Channel.Receive.Text;
  FRoom.Add(Channel);
  try
    Broadcast('server', Name + ' joined');
    // Ends when the client says that it sends no more
    for var Said in Channel do
      Broadcast(Name, Said.Text);
  finally
    FRoom.Remove(Channel);
  end;
  Broadcast('server', Name + ' left');
  // Returning ends the WebSocket with the closing handshake
end;

function TChatServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/chat' then
    // A request that is not a WebSocket handshake gets 400 Bad Request (or the like)
    Exit(TWebSocket.Accept(Request, Chat));
  Result := THttpServerResponse.Text('not found', 404);
end;

type
  // One person at a keyboard: a WebSocket with a typed channel on it
  TChatClient = class(TRefObject)
  private
    FName: string;
    FChannel: TRemoteChannel<TChatLine>;
  public
    constructor Create(const Url, Name: string);
    procedure Say(const Text: string);
    procedure Hear;
    procedure Leave;
  end;

constructor TChatClient.Create(const Url, Name: string);
begin
  inherited Create;
  FName := Name;
  var Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.None;
  FChannel := TRemoteChannel<TChatLine>.Create(TWebSocket.Connect(Url, Options));
  FChannel.Send(Line('', Name));
end;

procedure TChatClient.Say(const Text: string);
begin
  FChannel.Send(Line('', Text));
end;

procedure TChatClient.Hear;
begin
  var Heard := FChannel.Receive;
  WriteLn('  ', FName, ' hears ', Heard.From, ': ', Heard.Text);
end;

procedure TChatClient.Leave;
begin
  // Closes the connection under the channel: says that this side sends no more, which ends the
  // server's for-in loop, then runs the closing handshake of the WebSocket. The handshake waits
  // for the server's closing frame, which its handler sends when it returns.
  FChannel.Connection.Close;
end;

begin
  var Chat := TChatServer.Create;
  var Server := THttpServer.Create(Chat.Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Url := 'ws://' + Server.LocalEndPoints[0].ToString + '/chat';
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  WriteLn('alice joins');
  var Alice := TChatClient.Create(Url, 'alice');
  Alice.Hear;
  WriteLn('bob joins');
  var Bob := TChatClient.Create(Url, 'bob');
  Alice.Hear;
  Bob.Hear;

  WriteLn('alice says hi');
  Alice.Say('hi bob');
  Alice.Hear;
  Bob.Hear;
  WriteLn('bob answers');
  Bob.Say('hello alice');
  Alice.Hear;
  Bob.Hear;

  WriteLn('bob leaves');
  Bob.Leave;
  Alice.Hear;
  Alice.Leave;

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
