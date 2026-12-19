// puy-test: native-only, tls, test-ext, test-net=native
// One task may read while another writes; a read and a write that start together share one
// handshake, and a second read at the same time is refused.
program TlsFullDuplex;

uses System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

function ReadText(const Stream: TStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

procedure WriteText(const Stream: TStream; const Text: string);
begin
  var Buffer := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Buffer, Length(Buffer));
end;

begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<string>(
    function: string
    begin
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      Tls.WriteTimeout := 5000;
      // The server writes only after it has read, so the client's read waits meanwhile.
      Result := ReadText(Tls, 4);
      WriteText(Tls, 'pong');
      Result := Result + ' ' + ReadText(Tls, 3);
      WriteText(Tls, 'bye');
      var Rest: TBytes;
      SetLength(Rest, 1);
      Result := Result + ' EOF=' + IntToStr(Tls.Read(Rest, 1));
      Tls.Close;
    end);

  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, 5000);
  Client.ReadTimeout := 5000;
  Client.WriteTimeout := 5000;
  // The reader starts the handshake; the write below waits for it instead of failing.
  var Reader := TTask.Future<string>(
    function: string
    begin
      Result := ReadText(Client, 4);
    end);
  TTask.Yield;
  WriteText(Client, 'ping');
  WriteLn('client read: ', Reader.Value);

  var Second := TTask.Future<string>(
    function: string
    begin
      Result := ReadText(Client, 3);
    end);
  TTask.Yield;
  try
    ReadText(Client, 3);
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteText(Client, 'end');
  WriteLn('client read: ', Second.Value);
  Client.Close;
  WriteLn('server: ', Server.Value);
  Listener.Close;
end.
