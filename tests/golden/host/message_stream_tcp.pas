// puy-test: test-net, clock=0
program MessageStreamTcp;

// TMessageStream over one TCP connection in both directions: a request and a reply per
// message, Close sending the end of messages, and a peer that drops the connection without
// it, which the receiving side reports as an error rather than as the end.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.IO.Messages, Puy.Tasks;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Text(const Data: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(Data);
end;

begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Target := Listener.LocalEndPoint;

  var Server := TTask.Future<string>(
    function: string
    begin
      var Conn: IMessageConnection := TMessageStream.Create(Listener.Accept);
      var Request: TBytes := nil;
      Result := '';
      while Conn.ReceiveMessage(Request) do
      begin
        Result := Result + Text(Request) + ';';
        Conn.SendMessage(Bytes(UpperCase(Text(Request))));
      end;
      Conn.Close;
    end);
  var Client: IMessageConnection := TMessageStream.Create(TTcpClient.Connect(Target));
  var Reply: TBytes;
  var Words: TArray<string> := ['one', 'two', 'three'];
  for var Word in Words do
  begin
    Client.SendMessage(Bytes(Word));
    Client.ReceiveMessage(Reply);
    WriteLn(Word, ' -> ', Text(Reply));
  end;
  Client.CloseSend;
  WriteLn('server got: ', Server.Value);
  WriteLn('end: ', Client.ReceiveMessage(Reply));
  Client.Close;

  // The peer closes the socket itself, without the end of messages.
  var Dropped := TTask.Future(
    procedure
    begin
      var Socket := Listener.Accept;
      var Conn: IMessageConnection := TMessageStream.Create(Socket);
      Conn.SendMessage(Bytes('last'));
      Socket.Close;
    end);
  Client := TMessageStream.Create(TTcpClient.Connect(Target));
  WriteLn(Client.ReceiveMessage(Reply), ' ', Text(Reply));
  try
    Client.ReceiveMessage(Reply);
  except
    on E: EMessageStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Dropped.Wait;
  Client.Close;
  Listener.Close;
end.
