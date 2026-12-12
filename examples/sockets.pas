program Sockets;

// Sockets on the loopback interface: a line-based TCP key-value server that serves each
// connection in a task of its own, clients that talk to it at the same time, a UDP request and
// reply, and TPoll waiting on several sockets at once.

uses
  Puy.IO,
  Puy.IO.Poll,
  Puy.Net.Sockets,
  Puy.Tasks,
  System.Classes,
  System.Generics.Collections,
  System.SysUtils;

type
  // The server's store. Every task of the isolate runs in turns, so the dictionary needs no lock.
  TStore = class(TRefObject)
  private
    FValues: TDictionary<string, string>;
  public
    constructor Create;
    destructor Destroy; override;
    function Execute(const Command: string): string;
  end;

constructor TStore.Create;
begin
  inherited Create;
  FValues := TDictionary<string, string>.Create;
end;

destructor TStore.Destroy;
begin
  FValues.Free;
  inherited;
end;

// Cuts the first word off Text: returns it and leaves the rest in Text.
function NextWord(var Text: string): string;
begin
  var Space := Text.IndexOf(' ');
  if Space < 0 then
  begin
    Result := Text;
    Text := '';
  end
  else
  begin
    Result := Text.Substring(0, Space);
    Text := Text.Substring(Space + 1);
  end;
end;

// Commands: SET <key> <value>, GET <key>, KEYS.
function TStore.Execute(const Command: string): string;
begin
  var Rest := Command;
  var Verb := NextWord(Rest).ToUpper;
  if Verb = 'SET' then
  begin
    var Key := NextWord(Rest);
    FValues.AddOrSetValue(Key, Rest);
    Result := 'OK';
  end
  else if Verb = 'GET' then
  begin
    if not FValues.TryGetValue(Rest, Result) then
      Result := 'NONE';
  end
  else if Verb = 'KEYS' then
    Result := string.Join(',', FValues.Keys.ToArray)
  else
    Result := 'ERR unknown command ' + Command.QuotedString;
end;

// Serves one connection: a reply line for each request line, until the client closes.
procedure Serve(const Store: TStore; const Connection: TTcpClient);
begin
  var Reader := TStreamReader.Create(Connection, TEncoding.UTF8);
  while not Reader.EndOfStream do
    Connection.WriteText(Store.Execute(Reader.ReadLine) + #10);
  Connection.Close;
end;

procedure KeyValueServer;
begin
  var Store := TStore.Create;
  // Port 0 lets the OS choose a free port.
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  WriteLn('key-value server on ', Listener.LocalEndPoint.ToString);
  var Accepting := TTask.Future(
    procedure
    begin
      while True do
      begin
        var Connection := Listener.Accept;
        TTask.Future(
          procedure
          begin
            Serve(Store, Connection);
          end
        );
      end;
    end
  );

  // Three clients at once; each sends its requests and reads the replies.
  var Requests: TArray<TArray<string>> := [
    ['SET fruit apple', 'GET fruit'],
    ['SET color green', 'GET shape'],
    ['set count 3', 'PING']
  ];
  var Clients: TArray<IFuture<string>> := nil;
  for var Lines in Requests do
    Clients := Clients + [
      TTask.Future<string>(
        function: string
        begin
          var Client := TTcpClient.Connect(Listener.LocalEndPoint);
          var Reader := TStreamReader.Create(Client, TEncoding.UTF8);
          Result := '';
          for var Line in Lines do
          begin
            Client.WriteText(Line + #10);
            Result := Result + Format('  %-16s -> %s', [Line, Reader.ReadLine]) + #10;
          end;
          // Closing our side ends the server's loop for this connection.
          Client.ShutdownWrite;
          Client.Close;
        end
      )
    ];
  for var I := 0 to High(Clients) do
    Write('client ', I + 1, ':', #10, Clients[I].Value);

  var Last := TTcpClient.Connect('localhost', Listener.LocalEndPoint.Port);
  Last.WriteText('KEYS'#10);
  WriteLn('all keys: ', TStreamReader.Create(Last, TEncoding.UTF8).ReadLine);
  Last.Close;

  // Canceling the accepting task ends its Accept with ECanceledError.
  Accepting.Cancel;
  try
    Accepting.Wait;
  except
    on E: ECanceledError do
      WriteLn('server stopped');
  end;
  Listener.Close;
end;

function Text(const Bytes: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(Bytes);
end;

procedure UdpAndPoll;
begin
  // UDP keeps the boundaries of each datagram and tells where it came from.
  var Server := TUdpSocket.Bind(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Client := TUdpSocket.Bind(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Client.SendTo(TEncoding.UTF8.GetBytes('ping'), Server.LocalEndPoint);
  var From: TIPEndPoint;
  WriteLn('udp server got ''', Text(Server.ReceiveFrom(From)), '''');
  Server.SendTo(TEncoding.UTF8.GetBytes('pong'), From);
  WriteLn('udp client got ''', Text(Client.ReceiveFrom(From)), '''');

  // TPoll waits on several sockets and says which are ready, by the tag given to Add.
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Poll := TPoll.Create;
  Poll.Add(Listener, [TPollEvent.Read], 1);
  Poll.Add(Server, [TPollEvent.Read], 2);
  WriteLn('ready at first: ', Length(Poll.Wait(0)));
  Client.SendTo(TEncoding.UTF8.GetBytes('hello again'), Server.LocalEndPoint);
  var Conn := TTcpClient.Connect(Listener.LocalEndPoint);
  var Seen := 0;
  while Seen < 2 do
    for var Ready in Poll.Wait(1000) do
    begin
      Inc(Seen);
      case Ready.Tag of
        1:
        begin
          var Accepted := Listener.Accept;
          WriteLn('poll: a connection from ', Accepted.RemoteEndPoint.Address.ToString);
          Accepted.Close;
        end;
        2: WriteLn('poll: datagram ''', Text(Server.ReceiveFrom(From)), '''');
      end;
    end;
  Conn.Close;
  Listener.Close;
  Server.Close;
  Client.Close;
end;

begin
  KeyValueServer;
  UdpAndPoll;
end.
