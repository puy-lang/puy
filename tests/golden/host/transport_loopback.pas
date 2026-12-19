// puy-test: test-net, clock=0, random=12345
program TransportLoopback;

// TTransport.Listen and TTransport.Dial build the TCP, Unix domain socket and WebSocket layers
// from an address string, and the concrete listeners serve as IStreamListener.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.Net.Sockets, Puy.Net.Transport, Puy.Tasks;

function ReadText(Stream: TIOStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

procedure WriteText(Stream: TIOStream; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

// Accepts one connection, answers what it reads in upper case and closes it.
function Serve(const Listener: IStreamListener): IFuture<string>;
begin
  Result := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream(5000);
      Result := ReadText(Stream, 5);
      WriteText(Stream, UpperCase(Result));
      Stream.Close;
    end
  );
end;

procedure RoundTrip(const ListenAddress: string);
begin
  var Listener := TTransport.Listen(ListenAddress);
  var Server := Serve(Listener);
  var Client := TTransport.Dial(Listener.Address, 5000);
  WriteText(Client, 'hello');
  WriteLn(ListenAddress, ' -> ', Listener.Address, ': ', ReadText(Client, 5), ' ', Server.Value,
    ' ', Client.ClassName);
  Client.Close;
  Listener.Close;
end;

procedure ShowDialer(const Address: string);
begin
  var Dialer := TTransport.Dialer(Address);
  WriteLn(Address, ' -> ', Dialer.Address);
end;

begin
  RoundTrip('tcp://127.0.0.1:0');
  RoundTrip('tcp://[::1]:0');
  RoundTrip('TCP://localhost:0');
  RoundTrip('unix:/run/transport.sock');
  RoundTrip('unix:///run/transport.sock');
  RoundTrip('unix:relative.sock');
  RoundTrip('ws://127.0.0.1:0/echo');
  RoundTrip('WS://[::1]:0');

  // A listener on every address answers on both families.
  var Any := TTransport.Listen('tcp://:0');
  var Port := (Any as TTcpListener).LocalEndPoint.Port;
  WriteLn('tcp://:0 -> ', StringReplace(Any.Address, IntToStr(Port), '<port>', []));
  var Server := Serve(Any);
  var Client := TTransport.Dial('tcp://localhost:' + IntToStr(Port));
  WriteText(Client, 'again');
  WriteLn(ReadText(Client, 5), ' ', Server.Value);
  Any.Close;

  // The concrete listener is an IStreamListener and its own Accept still works.
  var Tcp := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var AsListener: IStreamListener := Tcp;
  var Accepted := TTask.Future<string>(
    function: string
    begin
      Result := Tcp.Accept(5000).ClassName;
    end
  );
  var Dialer: IStreamDialer := TTcpDialer.Create('127.0.0.1', Tcp.LocalEndPoint.Port);
  Dialer.Dial(5000).Close;
  WriteLn(Accepted.Value, ' ', AsListener.Address = 'tcp://' + Tcp.LocalEndPoint.ToString);
  AsListener.Close;
  try
    WriteLn(AsListener.Address);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    AsListener.AcceptStream;
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // The dialers keep the address they were given; tls:// fills in the server name.
  ShowDialer('tcp://example.test:80');
  ShowDialer('tcp://[2001:db8::1]:8080');
  ShowDialer('tls://example.test:443');
  ShowDialer('unix:/run/a.sock');
  ShowDialer('unix:///run/a.sock');
  ShowDialer('pipe:service');
  ShowDialer('ws://example.test/chat');
  ShowDialer('wss://example.test:8443');
  WriteLn(TUnixDialer.Create('/run/b.sock').Address, ' ', TTcpDialer.Create('::1', 7).Address);

  // The timeout of Dial covers the whole layer: here, a connection nobody answers.
  try
    TTransport.Dial('tcp://198.51.100.1:80', 50);
  except
    on E: ETimeoutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  // ... and a WebSocket server that never answers the handshake.
  var Silent := TTransport.Listen('tcp://127.0.0.1:0');
  try
    TTransport.Dial('ws://127.0.0.1:' + IntToStr((Silent as TTcpListener).LocalEndPoint.Port) + '/', 50);
  except
    on E: ETimeoutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Silent.Close;
  // ... and a name whose resolution never answers.
  try
    TTransport.Dial('tcp://unanswered.test:80', 50);
  except
    on E: ETimeoutError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TTransport.Dial('tcp://127.0.0.1:1');
  except
    on E: ESocketError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  try
    TTransport.Dial('unix:/run/missing.sock');
  except
    on E: ESocketError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  var Unresolved: TArray<string> := ['tcp://nowhere.test:0', 'tcp://empty.test:0'];
  for var Address in Unresolved do
    try
      TTransport.Listen(Address);
    except
      on E: ESocketError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
    end;
end.
