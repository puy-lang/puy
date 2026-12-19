program TransportAddressErrors;

// The address strings TTransport refuses, and the argument checks of the dialers and listeners,
// all made before any connection is tried. The ws:// and wss:// addresses it accepts read back
// with their default ports, path and query.
uses
  System.SysUtils, Puy.IO, Puy.IO.Pipes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Net.Transport,
  Puy.Net.WebSocket;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  var Bad: TArray<string> := [
    '', 'example.test:80', ':80', 'udp://example.test:53', 'tcp:example.test:80',
    'tcp://example.test', 'tcp://example.test:', 'tcp://:80', 'tcp://example.test:0',
    'tcp://example.test:65536', 'tcp://example.test:99999999999', 'tcp://example.test:8o',
    'tcp://example.test:-1', 'tcp://example.test:080', 'tcp://[example.test]:80', 'tcp://[127.0.0.1]:80', 'tcp://::1:80', 'tcp://[::1]', 'tcp://[::1:80', 'tcp://[]:80',
    'tcp://example.test:80/', 'tcp://example.test:80?a', 'tls://example.test', 'unix:',
    'unix://', 'unix://host/run/a.sock', 'pipe:', 'ws:example.test', 'wss://', 'ws:///chat',
    'ws://example.test:0/', 'ws://example.test:/', 'ws://::1/', 'ws://example.test/#top',
    'ws://user:secret@example.test/'
  ];
  for var Address in Bad do
    try
      TTransport.Dialer(Address);
      WriteLn('accepted: ', Address);
    except
      on E: EArgumentException do Show(E);
    end;

  var Good: TArray<string> := [
    'ws://example.test', 'WSS://example.test', 'ws://example.test:8080/chat?room=1',
    'ws://example.test?x', 'wss://[::1]:8443/a/b'
  ];
  for var Address in Good do
    WriteLn(Address, ' -> ', TTransport.Dialer(Address).Address);
  // A ws:// dialer is checked like TWebSocketDialer.Create (TTransportOptions.Default fills it).
  try
    TTransport.Dialer('ws://example.test/', Default(TTransportOptions));
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;

  // Listen takes an empty host and port 0, and refuses tls://, wss:// and a query.
  var ListenBad: TArray<string> := [
    'tcp://example.test', 'tcp://:65536', 'tls://:443', 'TLS://127.0.0.1:443', 'unix:', 'pipe:',
    'wss://:443/', 'ws://:0/chat?x', 'ws://:65536/'
  ];
  for var Address in ListenBad do
    try
      TTransport.Listen(Address);
      WriteLn('accepted: ', Address);
    except
      on E: EArgumentException do Show(E);
    end;

  // Dial checks the timeout before the address.
  try
    TTransport.Dial('nonsense', -2);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    TTransport.Dial('nonsense');
  except
    on E: EArgumentException do Show(E);
  end;

  try
    TTcpDialer.Create('', 80);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TUnixDialer.Create('');
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TNamedPipeDialer.Create('');
  except
    on E: EArgumentException do Show(E);
  end;
  var Options := Default(TTlsClientOptions);
  try
    TTlsDialer.Create(nil, Options);
  except
    on E: EArgumentNilException do Show(E);
  end;
  try
    TTlsDialer.Create(TTcpDialer.Create('example.test', 443), Options);
  except
    on E: EArgumentException do Show(E);
  end;
  try
    TTlsListener.Create(nil, Default(TTlsServerOptions));
  except
    on E: EArgumentNilException do Show(E);
  end;

  var Dialers: TArray<IStreamDialer> := [
    TTcpDialer.Create('example.test', 80), TUnixDialer.Create('/run/a.sock'),
    TNamedPipeDialer.Create('service'), TTransport.Dialer('tls://example.test:443'),
    TTransport.Dialer('ws://example.test/')
  ];
  for var Dialer in Dialers do
    try
      Dialer.Dial(-2);
    except
      on E: EArgumentOutOfRangeException do Show(E);
    end;
end.
