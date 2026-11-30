program HttpServerSignals;

// A real SIGTERM lets the server return after sending the active response; the program
// continues and exits normally.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpServer,
  Puy.Isolates, Puy.Process, Puy.Tasks;

begin
  var Entered := TChannel<Boolean>.Create(1);
  var Proceed := TChannel<Boolean>.Create(1);
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Entered.Send(True);
      Proceed.Receive;
      Result := THttpServerResponse.Text('finished');
    end);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var EndPoint := Server.LocalEndPoints[0];
  var Sender := TTask.Future(
    procedure
    begin
      Entered.Receive;
      TCommand.Create('/bin/sh').Args(['-c', 'kill -TERM $PPID']).Status;
      TTask.Select([TTask.After(100)]);
      Proceed.Send(True);
    end);
  var Client := TTask.Future(
    procedure
    begin
      var Socket := TTcpClient.Connect(EndPoint);
      Socket.WriteText('GET / HTTP/1.1'#13#10'Host: localhost'#13#10#13#10);
      var Reader := THttpReader.Create(Socket, THttpLimits.ClientDefault);
      var Head := Reader.ReadResponseHead;
      var Body := Reader.OpenResponseBody(Head, 'GET');
      var Bytes: TBytes;
      SetLength(Bytes, 8);
      Body.ReadBuffer(Bytes, Length(Bytes));
      WriteLn(Head.StatusCode, ' [', Head.Headers.Value('Connection'), '] ', TEncoding.UTF8.GetString(Bytes));
      WriteLn('closed: ', Reader.ReadResponseHead = nil);
    end);
  Server.Run;
  Client.Wait;
  WriteLn('returned');
  Sender.Wait;
  WriteLn('cleanup');
end.
