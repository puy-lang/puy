// puy-test: test-net, clock=0, long-host-operation=1000, merge-stderr
program TasksLongHostOperationEvents;

// W0029 (docs/spec/tasks.md 5.5) does not watch waits for a peer or an event: accepting a
// connection and reading from it wait past the time (1 s) without a warning. The runner moves
// the fixed clock on to the time to warn at whenever the isolate waits, so a watched wait
// would be warned of.
uses
  System.SysUtils, System.Diagnostics, Puy.Net.Sockets, Puy.Tasks;

begin
  var Watch := TStopwatch.StartNew;
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var Peer := TTask.Future<Integer>(
    function: Integer
    begin
      Sleep(3000);
      var Client := TTcpClient.Connect(Listener.LocalEndPoint);
      Sleep(3000);
      Client.WriteText('hello');
      Client.Close;
      Result := 0;
    end);
  var Server := Listener.Accept;
  WriteLn('accepted after ', Watch.ElapsedMilliseconds, ' ms');
  var Buffer: TBytes;
  SetLength(Buffer, 16);
  var Count := Server.Read(Buffer, Length(Buffer));
  WriteLn('read ', TEncoding.UTF8.GetString(Buffer, 0, Count), ' after ',
    Watch.ElapsedMilliseconds, ' ms');
  Peer.Wait;
  Server.Close;
  Listener.Close;
  WriteLn('done');
end.
