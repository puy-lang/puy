program ChatServer;

// A chat server for the browser examples next to this file (docs/guide/web.md). It runs until
// it gets SIGINT or SIGTERM (Ctrl+C), and serves on one port:
//
//   /chat          a chat room over WebSocket: a TRemoteChannel<TChatLine> on each connection
//                  (chat_client.pas). The first line a client sends is its name; every later
//                  line goes to everyone in the room.
//   /api/members   who is in the room and how many lines were said, as JSON
//                  (fetch_members.pas)
//   anything else  the files under --root, if given: the folders `puy build --target web`
//                  wrote, so that the pages and the server share one origin
//
// Options (all optional):
//   --port <n>             the port on the loopback interface (8080; 0 picks a free one)
//   --root <dir>           the folder whose files it serves
//   --allow-origin <url>   a page of another origin that may use the room and the API, such as
//                          http://localhost:5173 (repeatable; * allows any)
//
// The first line it writes is the URL it listens on. The same room without a browser, server
// and clients in one program, is ../chat_room.pas.

uses
  Puy.IO.Channels,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  System.Generics.Collections,
  System.JSON,
  System.SysUtils;

type
  // What goes over the channel, both ways: chat_client.pas declares the same record. From is
  // empty in a line a client sends: the server fills it in, so that no client can speak for
  // another.
  TChatLine = record
    From: string;
    Text: string;
  end;

  TMember = record
    Name: string;
    Channel: TRemoteChannel<TChatLine>;
  end;

  TChatServer = class(TRefObject)
  private
    // The handlers run in tasks of the same isolate, which take turns, so these need no lock
    FRoom: TList<TMember>;
    FLines: Integer;
    FAllowedOrigins: TArray<string>;
    FFiles: THttpHandler;
    procedure Broadcast(const From, Text: string);
    procedure Leave(const Channel: TRemoteChannel<TChatLine>);
    procedure Chat(Ws: TWebSocket);
    function Members(const Request: THttpServerRequest): THttpServerResponse;
    function AllowedOrigin(const Request: THttpServerRequest): string;
  public
    constructor Create(const Root: string; const AllowedOrigins: TArray<string>);
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

function Line(const From, Text: string): TChatLine;
begin
  Result := Default(TChatLine);
  Result.From := From;
  Result.Text := Text;
end;

constructor TChatServer.Create(const Root: string; const AllowedOrigins: TArray<string>);
begin
  inherited Create;
  FRoom := TList<TMember>.Create;
  FAllowedOrigins := AllowedOrigins;
  if Root <> '' then
    FFiles := THttpFileHandler.Create(Root);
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
      Member.Channel.Send(Line(From, Text));
    except
      // A member whose connection broke stays in the room until its own handler ends; skip it
      // instead of failing the handler that broadcasts
      on E: ESocketError do
      begin
      end;
    end;
end;

procedure TChatServer.Leave(const Channel: TRemoteChannel<TChatLine>);
begin
  for var I := FRoom.Count - 1 downto 0 do
    if FRoom[I].Channel = Channel then
      FRoom.Delete(I);
end;

procedure TChatServer.Chat(Ws: TWebSocket);
begin
  var Member := Default(TMember);
  Member.Channel := TRemoteChannel<TChatLine>.Create(Ws);
  Member.Name := Member.Channel.Receive.Text.Trim;
  if Member.Name = '' then
    Member.Name := 'guest';
  FRoom.Add(Member);
  try
    Broadcast('server', Member.Name + ' joined');
    // Ends when the client says that it sends no more
    for var Said in Member.Channel do
    begin
      Inc(FLines);
      Broadcast(Member.Name, Said.Text);
    end;
  finally
    Leave(Member.Channel);
  end;
  Broadcast('server', Member.Name + ' left');
  // Returning ends the WebSocket with the closing handshake
end;

function TChatServer.AllowedOrigin(const Request: THttpServerRequest): string;
begin
  // A page of the same origin sends no Origin with a GET, or one the browser does not check
  var Origin := Request.Headers.Value('Origin');
  for var Allowed in FAllowedOrigins do
    if Allowed = '*' then
      Exit('*')
    else if (Origin <> '') and SameText(Allowed, Origin) then
      Exit(Origin);
  Result := '';
end;

function TChatServer.Members(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Names := TJSONArray.Create;
  for var Member in FRoom do
    Names.Add(Member.Name);
  var Answer := TJSONObject.Create;
  Answer.AddPair('members', Names);
  Answer.AddPair('lines', TJSONNumber.Create(FLines));
  Result := THttpServerResponse.Text(Answer.ToJSON).WithHeader('Content-Type', 'application/json');
  // CORS: a page of another origin may read the answer only if the server says so
  var Origin := AllowedOrigin(Request);
  if Origin <> '' then
  begin
    Result.WithHeader('Access-Control-Allow-Origin', Origin);
    if Origin <> '*' then
      Result.WithHeader('Vary', 'Origin');
  end;
end;

function TChatServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/chat' then
  begin
    // The browser sends the page's Origin with the handshake: the same origin as the server
    // always passes, others only if listed
    var Options := TWebSocketAcceptOptions.Default;
    Options.AllowedOrigins := FAllowedOrigins;
    Exit(TWebSocket.Accept(Request, Options, Chat));
  end;
  if Request.Path = '/api/members' then
  begin
    if Request.Method <> 'GET' then
      Exit(THttpServerResponse.Text('method not allowed', 405).WithHeader('Allow', 'GET'));
    Exit(Members(Request));
  end;
  if Assigned(FFiles) then
    Exit(FFiles(Request));
  Result := THttpServerResponse.Text('not found', 404);
end;

begin
  var Port := 8080;
  var Root := '';
  var Origins: TArray<string> := [];
  var I := 1;
  while I <= ParamCount do
  begin
    var Name := ParamStr(I);
    if I = ParamCount then
      raise EArgumentException.Create(Name + ' needs a value');
    var Value := ParamStr(I + 1);
    if Name = '--port' then
      Port := StrToInt(Value)
    else if Name = '--root' then
      Root := Value
    else if Name = '--allow-origin' then
      Origins := Origins + [Value]
    else
      raise EArgumentException.Create('unknown option ' + Name);
    Inc(I, 2);
  end;

  var Chat := TChatServer.Create(Root, Origins);
  var Server := THttpServer.Create(Chat.Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, Port));
  WriteLn('chat server on http://', Server.LocalEndPoints[0].ToString);
  Flush(Output);
  // Until SIGINT or SIGTERM: the server stops taking connections, lets the ones it serves end
  // (the WebSockets get the closing handshake), then Run returns
  Server.Run;
  WriteLn('chat server stopped');
end.
