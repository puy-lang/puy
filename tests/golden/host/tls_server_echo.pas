// puy-test: native-only, tls, test-ext, test-net=native
// Both ends exchange application data over TLS, then the server reads a clean EOF.
program TlsServerEcho;

uses System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

function CertificateDerLength(const Pem: string): Integer;
const
  Header = '-----BEGIN CERTIFICATE-----';
begin
  var First := Length(Header) + 1;
  var Count := 0;
  var Padding := 0;
  var Body := Copy(Pem, First, Pos('-----END CERTIFICATE-----', Pem) - First);
  for var Ch in Body do
  begin
    if Ch > ' ' then
      Inc(Count);
    if Ch = '=' then
      Inc(Padding);
  end;
  Result := Count div 4 * 3 - Padding;
end;

begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  Options.MinVersion := TTlsVersion.Tls13;
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Server := TTask.Future<string>(
    function: string
    begin
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      Tls.WriteTimeout := 5000;
      var Buffer: TBytes;
      SetLength(Buffer, 5);
      Tls.ReadBuffer(Buffer, Length(Buffer));
      Tls.WriteBuffer(Buffer, Length(Buffer));
      Result := TEncoding.UTF8.GetString(Buffer) + ' ' + IntToStr(Length(Tls.PeerCertificates));
      if Tls.ProtocolVersion = TTlsVersion.Tls13 then
        Result := Result + ' TLS 1.3';
      Result := Result + ' EOF=' + IntToStr(Tls.Read(Buffer, Length(Buffer)));
      Tls.Close;
    end);

  var Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, 5000);
  Client.ReadTimeout := 5000;
  Client.WriteTimeout := 5000;
  var Buffer := TEncoding.UTF8.GetBytes('hello');
  Client.WriteBuffer(Buffer, Length(Buffer));
  SetLength(Buffer, 0);
  SetLength(Buffer, 5);
  Client.ReadBuffer(Buffer, Length(Buffer));
  WriteLn('client: ', TEncoding.UTF8.GetString(Buffer), ' ', Client.ProtocolVersion);
  var Peer := Client.PeerCertificates;
  WriteLn('server certificate length matches: ',
    Length(Peer[0]) = CertificateDerLength(Options.CertificatePem));
  Client.Close;
  WriteLn('server: ', Server.Value);
  Listener.Close;
end.
