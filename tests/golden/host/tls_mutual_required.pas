// puy-test: native-only, tls, test-ext, test-net=native
// Required client authentication checks presence, issuer, validity, and exclusions.
program TlsMutualRequired;

uses System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

type
  TOutcome = record
    Count: Integer;
    Failed: Boolean;
    Reason: TTlsErrorReason;
    Message: string;
  end;

procedure Exchange(const CertificateName: string; ExcludeRoot: Boolean);
begin
  var Fingerprint := TlsTestRootSha256('default', False);
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  Options.ClientAuth := TTlsClientAuth.Required;
  Options.ClientTrust := TTlsTrust.Create;
  Options.ClientTrust.AddCertificates(TlsTestRootPem('default'));
  if ExcludeRoot then
    Options.ClientTrust.ExcludeCertificate(Fingerprint);
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<TOutcome>(
    function: TOutcome
    begin
      Result := Default(TOutcome);
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      Tls.WriteTimeout := 5000;
      try
        Tls.Handshake;
        Result.Count := Length(Tls.PeerCertificates);
        var Buffer := TEncoding.UTF8.GetBytes('x');
        Tls.WriteBuffer(Buffer, 1);
      except
        on E: ETlsError do
        begin
          Result.Failed := True;
          Result.Reason := E.Reason;
          // Key generation changes the fingerprint. Check it separately and normalize it.
          if E.Reason = TTlsErrorReason.Excluded then
          begin
            if E.BlockedCertificate <> Fingerprint then
              raise Exception.Create('wrong excluded certificate');
            Result.Message := StringReplace(E.Message, Fingerprint, '<root>',
              [TReplaceFlag.rfReplaceAll]);
          end
          else
            Result.Message := E.Message;
        end;
      end;
      Tls.Close;
    end);

  var ClientOptions := Default(TTlsClientOptions);
  if CertificateName <> '' then
  begin
    ClientOptions.ClientCertificatePem := TlsTestCertificatePem(CertificateName);
    ClientOptions.ClientPrivateKeyPem := TlsTestPrivateKeyPem(CertificateName);
  end;
  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, ClientOptions, 5000);
  Client.ReadTimeout := 5000;
  try
    var Buffer: TBytes;
    SetLength(Buffer, 1);
    // In TLS 1.3 the rejection can arrive on the first read after the handshake.
    // A peer that closes with unread data may reset the connection before the alert arrives.
    Client.ReadBuffer(Buffer, 1);
    WriteLn('client: accepted');
  except
    // ETlsError derives from ESocketError, so it must come first.
    on E: ETlsError do
    begin
      if E.Reason <> TTlsErrorReason.HandshakeFailed then
        raise Exception.Create('unexpected client error: ' + E.Message);
      if (CertificateName = '') and (Pos('certificate_required', E.Message) = 0) then
        raise Exception.Create('unexpected client error: ' + E.Message);
      WriteLn('client: rejected');
    end;
    on E: ESocketError do
      WriteLn('client: rejected');
  end;
  var Outcome := Server.Value;
  if Outcome.Failed then
    WriteLn('server: ', Outcome.Reason, ' ', Outcome.Message)
  else
    WriteLn('server certificates: ', Outcome.Count);
  Client.Close;
  Listener.Close;
end;

begin
  Exchange('client', False);
  Exchange('', False);
  Exchange('client-other-ca', False);
  Exchange('client-expired', False);
  Exchange('client', True);
end.
