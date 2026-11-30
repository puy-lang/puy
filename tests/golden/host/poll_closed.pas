// puy-test: test-net, clock=0
program PollClosed;

// What a TPoll does with items that close: one closed before Wait leaves the poll, one closed
// by another task during Wait is returned with all its events. A task reading an item and
// another polling it both wake, and an item can be in two polls. A wrapper implements
// IPollable by its inner stream, and what it holds already is ready without waiting.
uses
  System.SysUtils, Puy.IO, Puy.IO.Poll, Puy.Net.Sockets, Puy.Tasks;

type
  // A stream that holds bytes of its own in front of a TCP connection.
  TBuffered = class(TRefObject, IPollable)
  private
    FInner: TTcpClient;
    FHeld: Integer;
  public
    constructor Create(Inner: TTcpClient; Held: Integer);
    function PollSource: TPollSource;
    function PollPending(Events: TPollEvents): TPollEvents;
  end;

constructor TBuffered.Create(Inner: TTcpClient; Held: Integer);
begin
  inherited Create;
  FInner := Inner;
  FHeld := Held;
end;

function TBuffered.PollSource: TPollSource;
begin
  Result := FInner.PollSource;
end;

function TBuffered.PollPending(Events: TPollEvents): TPollEvents;
begin
  Result := [];
  if (FHeld > 0) and (TPollEvent.Read in Events) then
    Result := [TPollEvent.Read];
end;

procedure Show(const Title: string; const Ready: TArray<TPollReady>);
begin
  var Line := Title + ':';
  for var R in Ready do
  begin
    Line := Line + ' ' + IntToStr(R.Tag);
    if TPollEvent.Read in R.Events then
      Line := Line + 'r';
    if TPollEvent.Write in R.Events then
      Line := Line + 'w';
  end;
  WriteLn(Line);
end;

begin
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  var A := TTcpClient.Connect(Listener.LocalEndPoint);
  var PeerA := Listener.Accept;
  var B := TTcpClient.Connect(Listener.LocalEndPoint);
  var PeerB := Listener.Accept;

  var Poll := TPoll.Create;
  Poll.Add(A, [TPollEvent.Read], 1);
  Poll.Add(B, [TPollEvent.Read], 2);
  WriteLn('count: ', Poll.Count);
  A.Close;
  WriteLn('count after close: ', Poll.Count);
  Show('without the closed', Poll.Wait(0));

  // Closed while waiting: ready with all its events.
  var Closer := TTask.Future(
    procedure
    begin
      Sleep(10);
      B.Close;
    end);
  Show('closed while waiting', Poll.Wait);
  Closer.Wait;
  WriteLn('count: ', Poll.Count);

  // A reader and a poller of the same connection, and a second poll, all wake. The reader
  // takes one byte, so the other stays to read.
  var C := TTcpClient.Connect(Listener.LocalEndPoint);
  var PeerC := Listener.Accept;
  Poll.Add(C, [TPollEvent.Read], 3);
  var Other := TPoll.Create;
  Other.Add(C, [TPollEvent.Read], 30);
  var Reader := TTask.Future<Integer>(
    function: Integer
    begin
      var Buffer: TBytes;
      SetLength(Buffer, 1);
      Result := C.Read(Buffer, 0, 1);
    end);
  var Poller := TTask.Future<Integer>(
    function: Integer
    begin
      Result := Length(Other.Wait);
    end);
  Sleep(10);
  PeerC.WriteText('ab');
  Show('poller', Poll.Wait);
  WriteLn('reader: ', Reader.Value);
  WriteLn('other poller: ', Poller.Value);

  // A wrapper holding bytes is ready at once; without them it waits for its connection.
  var D := TTcpClient.Connect(Listener.LocalEndPoint);
  var PeerD := Listener.Accept;
  var Held := TBuffered.Create(D, 1);
  var Empty := TBuffered.Create(D, 0);
  var Wrapped := TPoll.Create;
  Wrapped.Add(Held, [TPollEvent.Read, TPollEvent.Write], 4);
  Show('held', Wrapped.Wait);
  Wrapped.Remove(Held);
  Wrapped.Add(Empty, [TPollEvent.Read], 5);
  Show('empty', Wrapped.Wait(20));
  PeerD.WriteText('x');
  Show('inner', Wrapped.Wait);
  PeerA.Close;
  PeerB.Close;
end.
