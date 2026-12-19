// puy-test: clock=0, random=12345
program websocket_keepalive;

// The time limits of a WebSocket under the virtual clock, on both ends: Receive sends a ping
// after PingInterval with nothing received and gives up PongTimeout later (anything received
// counts), the closing handshake gives up at CloseTimeout (with and without a task that
// receives, and a client waiting for the server to end the connection), and a frame not written
// within WriteTimeout ends the connection. A shorter time limit of the caller still wins.
uses
  System.SysUtils, System.Classes, System.Math, System.Diagnostics, Puy.Net.Sockets,
  Puy.Net.WebSocket, Puy.Tasks, Puy.Isolates, Puy.Testing;

type
  // One end of a connection in memory: the chunks it writes go to the peer through a channel,
  // and a read waits on the channel from the peer (a wait the virtual clock moves past).
  TPipeEnd = class(TStream)
  public
    Name: string;
    Log: Boolean;
    Incoming: TChannel<TBytes>;
    Outgoing: TChannel<TBytes>;
    Pending: TBytes;
    Closed: Boolean;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

var
  Clock: TStopwatch;

function Stamp: string;
begin
  Result := Format('[%d]', [Clock.ElapsedMilliseconds]);
end;

function OpcodeName(B0: Byte): string;
begin
  case B0 and $0F of
    1: Result := 'text';
    2: Result := 'binary';
    8: Result := 'close';
    9: Result := 'ping';
    10: Result := 'pong';
  else
    Result := 'opcode ' + IntToStr(B0 and $0F);
  end;
end;

function TPipeEnd.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Length(Pending) = 0 then
  begin
    if Closed then
      raise EStreamError.Create('the stream is closed');
    try
      Pending := Incoming.Receive;
    except
      on E: EChannelClosed do
      begin
        // Closed under the read by this end, or the peer ended the connection
        if Closed then
          raise EStreamError.Create('the stream is closed');
        Exit(0);
      end;
    end;
  end;
  Result := Min(Count, Length(Pending));
  for var I := 0 to Result - 1 do
    Buffer[Offset + I] := Pending[I];
  Pending := Copy(Pending, Result, Length(Pending) - Result);
end;

function TPipeEnd.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Closed then
    raise EStreamError.Create('the stream is closed');
  if Log and (Count > 0) then
    WriteLn(Stamp, ' ', Name, ' sends ', OpcodeName(Buffer[Offset]));
  try
    Outgoing.Send(Copy(Buffer, Offset, Count));
  except
    on E: EChannelClosed do
      raise ESocketError.Create('cannot write to socket: broken pipe');
  end;
  Result := Count;
end;

function TPipeEnd.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

procedure TPipeEnd.Close;
begin
  if Closed then
    Exit;
  Closed := True;
  Outgoing.Close;
  // Wakes a read of this end that waits
  Incoming.Close;
end;

// The two ends of a connection; each direction holds Capacity chunks not read yet.
procedure Pair(out Server, Client: TPipeEnd; Capacity: Integer = 100);
begin
  var ToClient := TChannel<TBytes>.Create(Capacity);
  var ToServer := TChannel<TBytes>.Create(Capacity);
  Server := TPipeEnd.Create;
  Server.Name := 'server';
  Server.Incoming := ToServer;
  Server.Outgoing := ToClient;
  Client := TPipeEnd.Create;
  Client.Name := 'client';
  Client.Incoming := ToClient;
  Client.Outgoing := ToServer;
end;

procedure Show(E: Exception);
begin
  var Text := Stamp + ' ' + E.ClassName + ': ' + E.Message;
  if E is EWebSocketError then
    Text := Text + ' (code ' + IntToStr(EWebSocketError(E).CloseCode) + ')';
  WriteLn(Text);
end;

procedure ShowState(const Name: string; Ws: TWebSocket);
const
  States: array[TWebSocketState] of string = ('Connecting', 'Open', 'Closing', 'Closed');
begin
  WriteLn(Stamp, ' ', Name, ': ', States[Ws.State], ', CloseCode ', Ws.CloseCode);
end;

function NoPing: TWebSocketOptions;
begin
  Result := TWebSocketOptions.Default;
  Result.PingInterval := 0;
end;

procedure Section(const Title: string);
begin
  WriteLn('-- ', Title);
  Clock := TStopwatch.StartNew;
end;

// Sends Text from Ws after Ms milliseconds, in a task of its own.
procedure SendLater(Ws: TWebSocket; Ms: Integer; const Text: string);
begin
  TTask.Future(
    procedure
    begin
      Sleep(Ms);
      Ws.SendText(Text);
    end);
end;

procedure Answered;
begin
  Section('the server pings while nothing comes; the client answers each');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  B.Log := True;
  var S := TWebSocket.CreateServer(A);
  var C := TWebSocket.CreateClient(B, NoPing);
  var Reader := TTask.Future(
    procedure
    begin
      for var Msg in C do
        WriteLn(Stamp, ' client received ', Msg.Text);
      ShowState('client', C);
    end);
  SendLater(C, 50000, 'hello');
  var Got := S.Receive.Text;
  WriteLn(Stamp, ' server received ', Got);
  S.Close;
  ShowState('server', S);
  Reader.Wait;
end;

procedure ServerPongTimeout;
begin
  Section('the client does not receive: no pong for the server');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  var S := TWebSocket.CreateServer(A);
  var C := TWebSocket.CreateClient(B, NoPing);
  try
    S.Receive;
  except
    on E: EWebSocketError do
      Show(E);
  end;
  ShowState('server', S);
  ShowState('client', C);
end;

procedure ClientPongTimeout;
begin
  Section('the client pings with its own times; the server does not receive');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  B.Log := True;
  var S := TWebSocket.CreateServer(A, NoPing);
  var Options := TWebSocketOptions.Default;
  Options.PingInterval := 1000;
  Options.PongTimeout := 500;
  var C := TWebSocket.CreateClient(B, Options);
  try
    C.Receive;
  except
    on E: EWebSocketError do
      Show(E);
  end;
  ShowState('client', C);
  ShowState('server', S);
end;

procedure DataAfterPing;
begin
  Section('a message within PongTimeout counts as an answer');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  B.Log := True;
  var S := TWebSocket.CreateServer(A);
  var C := TWebSocket.CreateClient(B, NoPing);
  SendLater(C, 30000, 'late');
  var Got := S.Receive.Text;
  WriteLn(Stamp, ' server received ', Got);
  SendLater(C, 25000, 'later');
  Got := S.Receive.Text;
  WriteLn(Stamp, ' server received ', Got);
end;

procedure NoKeepAlive;
begin
  Section('PingInterval 0 sends no ping');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  var S := TWebSocket.CreateServer(A, NoPing);
  var C := TWebSocket.CreateClient(B, NoPing);
  SendLater(C, 100000, 'quiet');
  var Got := S.Receive.Text;
  WriteLn(Stamp, ' server received ', Got);
end;

procedure CallerLimit;
begin
  Section('a shorter time limit of the caller wins and leaves the WebSocket open');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  var S := TWebSocket.CreateServer(A);
  var C := TWebSocket.CreateClient(B, NoPing);
  try
    TTask.WithTimeout(
      5000,
      procedure
      begin
        S.Receive;
      end);
  except
    on E: ETimeoutError do
      Show(E);
  end;
  ShowState('server', S);
  SendLater(C, 1000, 'after');
  var Got := S.Receive.Text;
  WriteLn(Stamp, ' server received ', Got);
end;

procedure CloseUnanswered;
begin
  Section('Close gives up at CloseTimeout when the peer does not answer');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  var S := TWebSocket.CreateServer(A);
  var C := TWebSocket.CreateClient(B, NoPing);
  S.Close;
  ShowState('server', S);
  ShowState('client', C);
end;

procedure CloseWhileReceiving;
begin
  Section('a task that receives gives up at CloseTimeout after Close of another task');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  var S := TWebSocket.CreateServer(A, NoPing);
  var C := TWebSocket.CreateClient(B, NoPing);
  var Reader := TTask.Future(
    procedure
    begin
      try
        S.Receive;
      except
        on E: EWebSocketClosed do
          Show(E);
      end;
    end);
  Sleep(1000);
  S.Close;
  WriteLn(Stamp, ' Close returned');
  Reader.Wait;
  ShowState('server', S);
  ShowState('client', C);
end;

procedure CloseWhileWaitingForPong;
begin
  Section('a Close while the receiving task waits for a pong: CloseTimeout, not PongTimeout');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  var S := TWebSocket.CreateServer(A);
  var C := TWebSocket.CreateClient(B, NoPing);
  var Reader := TTask.Future(
    procedure
    begin
      try
        S.Receive;
      except
        on E: EWebSocketError do
          Show(E);
      end;
    end);
  Sleep(39000);
  S.Close;
  Reader.Wait;
  ShowState('server', S);
end;

procedure CloseWhileReceivingNotOwned;
begin
  Section('the same on a stream it does not own: the read that waits ends it');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  B.Log := True;
  var S := TWebSocket.CreateServer(A, NoPing, False);
  var C := TWebSocket.CreateClient(B, NoPing);
  var Reader := TTask.Future(
    procedure
    begin
      try
        S.Receive;
      except
        on E: EWebSocketClosed do
          Show(E);
      end;
    end);
  SendLater(C, 8000, 'late');
  Sleep(1000);
  S.Close;
  Reader.Wait;
  ShowState('server', S);
end;

procedure CloseWhileReceivingAnswered;
begin
  Section('the same with an answer: both ends close at once');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  B.Log := True;
  var S := TWebSocket.CreateServer(A, NoPing);
  var C := TWebSocket.CreateClient(B, NoPing);
  var ServerReader := TTask.Future(
    procedure
    begin
      for var Msg in S do
      begin
      end;
      ShowState('server', S);
    end);
  var ClientReader := TTask.Future(
    procedure
    begin
      for var Msg in C do
      begin
      end;
      ShowState('client', C);
    end);
  Sleep(1000);
  S.Close;
  ServerReader.Wait;
  ClientReader.Wait;
  Sleep(10000);
  WriteLn(Stamp, ' done');
end;

procedure ClientWaitsForEnd;
begin
  Section('a client waits for the server to end the connection until CloseTimeout');
  var A: TPipeEnd;
  var B: TPipeEnd;
  Pair(A, B);
  A.Log := True;
  B.Log := True;
  // The server's end does not close the stream: the connection stays up
  var S := TWebSocket.CreateServer(A, NoPing, False);
  var C := TWebSocket.CreateClient(B, NoPing);
  var Reader := TTask.Future(
    procedure
    begin
      try
        C.Receive;
      except
        on E: EWebSocketClosed do
          Show(E);
      end;
      ShowState('client', C);
    end);
  S.Close;
  ShowState('server', S);
  Reader.Wait;
end;

procedure WriteLimit;
begin
  Section('a frame not written within WriteTimeout ends the connection');
  var A: TPipeEnd;
  var B: TPipeEnd;
  // One chunk fits between the ends, and the server does not read
  Pair(A, B, 1);
  B.Log := True;
  var S := TWebSocket.CreateServer(A, NoPing);
  var Options := NoPing;
  Options.WriteTimeout := 1000;
  var C := TWebSocket.CreateClient(B, Options);
  C.SendText('one');
  try
    C.SendText('two');
  except
    on E: ETimeoutError do
      Show(E);
  end;
  ShowState('client', C);
end;

procedure BadOptions;
begin
  WriteLn('-- the options are checked');
  var Defaults := TWebSocketOptions.Default;
  WriteLn(
    'Default: PingInterval ', Defaults.PingInterval, ', PongTimeout ', Defaults.PongTimeout,
    ', CloseTimeout ', Defaults.CloseTimeout, ', WriteTimeout ', Defaults.WriteTimeout
  );
  for var Field := 0 to 3 do
  begin
    var Options := TWebSocketOptions.Default;
    case Field of
      0: Options.PingInterval := -1;
      1: Options.PongTimeout := -2;
      2: Options.CloseTimeout := -2;
      3: Options.WriteTimeout := -2;
    end;
    try
      TWebSocket.CreateClient(TBytesStream.Create, Options);
    except
      on E: EArgumentOutOfRangeException do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;
  // -1 is no limit, and 0 is a time like any other
  var Options := TWebSocketOptions.Default;
  Options.PongTimeout := -1;
  Options.CloseTimeout := 0;
  Options.WriteTimeout := 0;
  TWebSocket.CreateServer(TBytesStream.Create, Options);
  WriteLn('accepted');
end;

begin
  TTestClock.Freeze;
  Answered;
  ServerPongTimeout;
  ClientPongTimeout;
  DataAfterPing;
  NoKeepAlive;
  CallerLimit;
  CloseUnanswered;
  CloseWhileReceiving;
  CloseWhileWaitingForPong;
  CloseWhileReceivingNotOwned;
  CloseWhileReceivingAnswered;
  ClientWaitsForEnd;
  WriteLimit;
  BadOptions;
end.
