// puy-test: native-only, tls, test-ext, test-net=native
// Both peers see the selected ALPN, or the server's alert if there is no overlap.
program TlsServerAlpn;

uses System.SysUtils, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

type
  TOutcome = record
    Alpn: string;
    Failed: Boolean;
    Reason: TTlsErrorReason;
    Message: string;
  end;

procedure Exchange(const Protocol: string);
begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  Options.Alpn := ['h2', 'http/1.1'];
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<TOutcome>(
    function: TOutcome
    begin
      Result := Default(TOutcome);
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      try
        Tls.Handshake;
        Result.Alpn := Tls.NegotiatedAlpn;
      except
        on E: ETlsError do
        begin
          Result.Failed := True;
          Result.Reason := E.Reason;
          Result.Message := E.Message;
        end;
      end;
      Tls.Close;
    end);

  var ClientOptions := Default(TTlsClientOptions);
  if Protocol <> '' then
    ClientOptions.Alpn := [Protocol];
  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, ClientOptions, 5000);
  Client.ReadTimeout := 5000;
  try
    Client.Handshake;
    WriteLn('client ALPN: [', Client.NegotiatedAlpn, ']');
  except
    on E: ETlsError do WriteLn('client: ', E.Reason, ' ', E.Message);
  end;
  var Outcome := Server.Value;
  if Outcome.Failed then
    WriteLn('server: ', Outcome.Reason, ' ', Outcome.Message)
  else
    WriteLn('server ALPN: [', Outcome.Alpn, ']');
  Client.Close;
  Listener.Close;
end;

begin
  Exchange('http/1.1');
  Exchange('');
  Exchange('x');
end.
