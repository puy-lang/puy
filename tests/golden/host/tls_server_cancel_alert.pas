// puy-test: native-only, tls, test-ext, test-net=native
// Canceling a task while it sends a fatal TLS alert preserves the cancellation.
program TlsServerCancelAlert;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Tasks, Puy.Isolates, TestExt.Tls;

type
  TAlertStream = class(TMemoryStream)
  public
    ClientHello: TMemoryStream;
    Sending: TChannel<Integer>;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TAlertStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := ClientHello.Read(Buffer, Offset, Count);
end;

function TAlertStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Sending.Send(1);
  Sleep(10000);
  Result := Count;
end;

begin
  var Wire := TMemoryStream.Create;
  var ClientOptions := Default(TTlsClientOptions);
  ClientOptions.ServerName := 'localhost';
  ClientOptions.Alpn := ['x'];
  var Client := TTlsStream.Create(Wire, ClientOptions, False);
  try
    Client.Handshake;
  except
    // The memory stream ends after ClientHello, which is the only message the server needs.
    on E: ETlsError do
      if E.Reason <> TTlsErrorReason.Other then
        raise;
  end;
  Wire.Position := 0;

  var Inner := TAlertStream.Create;
  Inner.ClientHello := Wire;
  Inner.Sending := TChannel<Integer>.Create(1);
  var ServerOptions := Default(TTlsServerOptions);
  ServerOptions.CertificatePem := TlsTestCertificatePem('server');
  ServerOptions.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  ServerOptions.Alpn := ['h2'];
  var Server := TTlsStream.CreateServer(Inner, ServerOptions, False);
  var Pending := TTask.Future(procedure begin Server.Handshake end);
  TTask.WithTimeout(5000, procedure begin Inner.Sending.Receive end);
  Pending.Cancel;
  try
    Pending.Wait;
  except
    on E: Exception do WriteLn(E.ClassName);
  end;
  Server.Close;
  Client.Close;
end.
