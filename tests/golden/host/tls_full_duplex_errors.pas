// puy-test: native-only, tls, test-ext, test-net=native
// The edges of reading and writing at once: a second write is refused, an operation waiting for
// a handshake that fails sees the broken stream, and Close sends no close_notify during a write.
program TlsFullDuplexErrors;

uses System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

procedure SecondWrite;
begin
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('silent')));
  Tls.ReadTimeout := 5000;
  Tls.WriteTimeout := 300;
  var Data: TBytes;
  SetLength(Data, 1);
  // The silent server keeps the first write waiting for the handshake during the second write.
  var First := TTask.Future<Integer>(function: Integer begin Result := Tls.Write(Data, 1); end);
  TTask.Yield;
  try
    Tls.Write(Data, 1);
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn('first write: ', First.Value);
  except
    on E: Exception do WriteLn('first write: ', E.ClassName, ': ', E.Message);
  end;
  Tls.Close;
end;

procedure FailedHandshake;
begin
  var Tls := TTlsStream.Connect('localhost', Word(StartTlsServer('wrong-name')));
  Tls.ReadTimeout := 5000;
  Tls.WriteTimeout := 5000;
  var Data: TBytes;
  SetLength(Data, 1);
  var Reader := TTask.Future<TTlsErrorReason>(
    function: TTlsErrorReason
    begin
      Result := TTlsErrorReason.Other;
      try
        Tls.Read(Data, 1);
      except
        on E: ETlsError do Result := E.Reason;
      end;
    end);
  TTask.Yield;
  // This write waits for the reader's handshake, which fails.
  try
    Tls.Write(Data, 1);
  except
    on E: EStreamError do WriteLn('writer: ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('reader: ', Reader.Value);
  Tls.Close;
end;

procedure CloseDuringWrite;
begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  // The server answers one byte and then reads nothing until the client has closed.
  var Accepted := TTask.Future<TTlsStream>(
    function: TTlsStream
    begin
      Result := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Result.ReadTimeout := 5000;
      Result.WriteTimeout := 5000;
      var One: TBytes;
      SetLength(One, 1);
      Result.ReadBuffer(One, 1);
      Result.WriteBuffer(One, 1);
    end);

  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, 5000);
  Client.ReadTimeout := 5000;
  Client.WriteTimeout := 5000;
  var One: TBytes;
  SetLength(One, 1);
  Client.WriteBuffer(One, 1);
  // Reading the answer also takes the session tickets, so the close sends no reset.
  Client.ReadBuffer(One, 1);
  var Server := Accepted.Value;

  // More than the transport buffers hold while the server does not read.
  var Big: TBytes;
  SetLength(Big, 32 * 1024 * 1024);
  var Writer := TTask.Future<string>(
    function: string
    begin
      try
        Client.WriteBuffer(Big, Length(Big));
        Result := 'finished';
      except
        on E: Exception do Result := 'stopped';
      end;
    end);
  TTask.Yield;
  Client.Close;
  WriteLn('writer: ', Writer.Value);

  // Without close_notify the server sees the data end mid-stream.
  var Buffer: TBytes;
  SetLength(Buffer, 65536);
  try
    while Server.Read(Buffer, Length(Buffer)) > 0 do
      ;
    WriteLn('server: clean EOF');
  except
    on E: ETlsError do WriteLn('server: ', E.Reason);
  end;
  Server.Close;
  Listener.Close;
end;

begin
  SecondWrite;
  FailedHandshake;
  CloseDuringWrite;
end.
