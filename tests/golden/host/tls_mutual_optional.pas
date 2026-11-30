// puy-test: native-only, tls, test-ext, test-net=native
// Optional client authentication accepts an absent certificate and verifies one if offered.
program TlsMutualOptional;

uses System.SysUtils, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

procedure Exchange(ProvideCertificate: Boolean);
begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  Options.ClientAuth := TTlsClientAuth.Optional;
  Options.ClientTrust := TTlsTrust.Create;
  Options.ClientTrust.ReplaceWith(TlsTestRootPem('default'));
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<Integer>(
    function: Integer
    begin
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      Tls.Handshake;
      Result := Length(Tls.PeerCertificates);
      Tls.Close;
    end);

  var ClientOptions := Default(TTlsClientOptions);
  if ProvideCertificate then
  begin
    ClientOptions.ClientCertificatePem := TlsTestCertificatePem('client');
    ClientOptions.ClientPrivateKeyPem := TlsTestPrivateKeyPem('client');
  end;
  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, ClientOptions, 5000);
  Client.ReadTimeout := 5000;
  Client.Handshake;
  WriteLn('client certificates: ', Server.Value);
  Client.Close;
  Listener.Close;
end;

begin
  Exchange(False);
  Exchange(True);
end.
